use crate::{
    discovery::{Discovery, Scan},
    document::{Document, MAX_FILE},
    enrollment::{Enrollment, Status as EnrollmentStatus},
    enrollment_client::{Completion, Outcome},
    printing::{self, Options, Queue},
    store::{self, Job, Settings, Status, Store},
    web::Site,
};
use axum::{
    Json, Router,
    extract::{ConnectInfo, DefaultBodyLimit, Multipart, Path, Query, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    error::Error,
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{self, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    path::{Path as FilePath, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    net::TcpListener,
    sync::{Semaphore, oneshot},
};
use windows_service::{
    define_windows_service,
    service::{
        ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
        ServiceType,
    },
    service_control_handler::{self, ServiceControlHandlerResult, ServiceStatusHandle},
    service_dispatcher,
};

type BoxError = Box<dyn Error + Send + Sync>;
type Result<T> = std::result::Result<T, BoxError>;
type Api<T> = std::result::Result<T, ApiError>;
const SERVICE: &str = "PrintHub";

define_windows_service!(service_entry, service_main);

pub fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [cmd] if cmd == "service" => service_dispatcher::start(SERVICE, service_entry)?,
        [cmd] if cmd == "printers" => {
            println!("{}", serde_json::to_string_pretty(&printing::list()?)?)
        }
        [cmd, name] if cmd == "capabilities" => println!(
            "{}",
            serde_json::to_string_pretty(&printing::capabilities(&name.to_string_lossy())?)?
        ),
        [cmd, path] if cmd == "check-file" => {
            let file = Document::open(FilePath::new(path))?;
            let page = file.page(0)?;
            println!(
                "{}",
                json!({"pages":file.pages()?, "width_mm":page.width_mm, "height_mm":page.height_mm,
                "pixels":[page.pixels.width(),page.pixels.height()]})
            );
        }
        [cmd, root] if cmd == "init" => initialize(FilePath::new(root))?,
        [cmd, root] if cmd == "serve" => {
            initialize(FilePath::new(root))?;
            let (_hold, quit) = oneshot::channel();
            run(PathBuf::from(root), quit, None)?;
        }
        _ => println!(
            "print-hub serve <directory> | init <directory> | printers | capabilities <queue> | check-file <path>"
        ),
    }
    Ok(())
}

fn initialize(root: &FilePath) -> io::Result<()> {
    fs::create_dir_all(root.join("data"))
}

fn service_main(_: Vec<OsString>) {
    let (stop, quit) = oneshot::channel();
    let mut stop = Some(stop);
    let Ok(status) = service_control_handler::register(SERVICE, move |event| match event {
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        ServiceControl::Stop | ServiceControl::Shutdown => {
            if let Some(stop) = stop.take() {
                let _ = stop.send(());
            }
            ServiceControlHandlerResult::NoError
        }
        _ => ServiceControlHandlerResult::NotImplemented,
    }) else {
        return;
    };
    let result = std::env::current_exe()
        .map_err(Box::<dyn Error + Send + Sync>::from)
        .and_then(|exe| {
            let root = exe.parent().ok_or("无法定位服务安装目录。")?;
            let result = run(root.into(), quit, Some(&status));
            if let Err(error) = &result {
                log(root, &format!("启动或运行失败：{error}"));
            }
            result
        });
    let _ = report(
        &status,
        ServiceState::Stopped,
        if result.is_ok() { 0 } else { 1 },
    );
}

fn report(
    status: &ServiceStatusHandle,
    state: ServiceState,
    code: u32,
) -> windows_service::Result<()> {
    status.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: state,
        controls_accepted: if state == ServiceState::Running {
            ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN
        } else {
            ServiceControlAccept::empty()
        },
        exit_code: ServiceExitCode::Win32(code),
        checkpoint: 0,
        wait_hint: Duration::ZERO,
        process_id: None,
    })
}

fn run(
    root: PathBuf,
    quit: oneshot::Receiver<()>,
    status: Option<&ServiceStatusHandle>,
) -> Result<()> {
    let address: SocketAddr = fs::read_to_string(root.join("listen.txt"))
        .unwrap_or_else(|_| "127.0.0.1:8631".into())
        .trim()
        .parse()?;
    let web = Site::open(&root)?;
    let desk = Arc::new(Desk {
        store: Store::open(root.join("data"))?,
        uploads: Semaphore::new(2),
        drivers: Arc::new(Semaphore::new(4)),
        reads: Default::default(),
        layouts: Default::default(),
        lan: !address.ip().is_loopback(),
        started: std::time::Instant::now(),
        q5_device: Mutex::new(()),
        discovery: Arc::new(Discovery::new()),
        enrollment: Enrollment::open(&root, address.port()).map(Arc::new),
    });
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let stop_worker = Arc::new(AtomicBool::new(false));
    let work = Arc::clone(&desk);
    let stop = Arc::clone(&stop_worker);
    let work_root = root.clone();
    let server = routes(desk, web);
    runtime.block_on(async move {
        let socket = TcpListener::bind(address).await?;
        let cleanup = work.clone();
        tokio::spawn(async move {
            loop {
                let desk = cleanup.clone();
                let _ = system(move || desk.store.purge(86400)).await;
                tokio::time::sleep(Duration::from_secs(900)).await;
            }
        });
        let workers: Vec<_> = (0..2)
            .map(|_| {
                let (desk, root, stop) = (work.clone(), work_root.clone(), stop.clone());
                std::thread::spawn(move || worker(&desk, &root, &stop))
            })
            .collect();
        let result = async {
            if let Some(handle) = status {
                report(handle, ServiceState::Running, 0)?;
            }
            log(&root, &format!("网页服务监听 {address}"));
            println!("页坞打印 http://{address}/");
            axum::serve(
                socket,
                server.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(async move {
                let _ = quit.await;
            })
            .await?;
            Ok::<_, BoxError>(())
        }
        .await;
        stop_worker.store(true, Ordering::Release);
        work.store.wake();
        let (finished, wait) = oneshot::channel();
        std::thread::spawn(move || {
            for worker in workers {
                let _ = worker.join();
            }
            let _ = finished.send(());
        });
        let _ = tokio::time::timeout(Duration::from_secs(15), wait).await;
        result
    })
}

fn log(root: &FilePath, entry: &str) {
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("data/service.log"))
    {
        let _ = writeln!(file, "{} {entry}", store::now());
    }
}

fn worker(desk: &Desk, root: &FilePath, stop: &AtomicBool) {
    while !stop.load(Ordering::Acquire) {
        let job = match desk.store.claim() {
            Ok(Some(job)) => job,
            Ok(None) => {
                desk.store.wait(stop);
                continue;
            }
            Err(error) => {
                log(root, &format!("无法读取等待任务：{error}"));
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
        };
        let result = Document::open(&desk.store.document(&job.id)).and_then(|document| {
            let _exclusive = (job.options.width.is_some()
                && printing::queue_link(&job.printer)?.is_q5())
            .then(|| desk.q5_device.lock().unwrap());
            printing::deliver(
                &job.printer,
                &job.title(),
                &job.options,
                job.copies,
                &document,
                |id| {
                    desk.store.change(&job.id, |row| {
                        row.windows_id = Some(id);
                        Ok(())
                    })?;
                    Ok(())
                },
            )
        });
        let changed = desk.store.change(&job.id, |row| {
            match result {
                Ok((id, stats)) => {
                    row.usage = Some(stats);
                    row.status = Status::HandedOff;
                    row.windows_id = Some(id);
                }
                Err(ref error) => {
                    row.status = if row.windows_id.is_some() {
                        Status::Uncertain
                    } else {
                        Status::Failed
                    };
                    row.error = Some(error.to_string());
                }
            }
            Ok(())
        });
        if let Err(error) = changed {
            log(
                root,
                &format!("无法保存任务 {} 的最终状态：{error}", job.id),
            );
        }
    }
}

pub(crate) struct Desk {
    pub(crate) store: Store,
    pub(crate) uploads: Semaphore,
    drivers: Arc<Semaphore>,
    reads: Cache<printing::Capabilities>,
    layouts: Cache<printing::Layout>,
    lan: bool,
    pub(crate) started: std::time::Instant,
    q5_device: Mutex<()>,
    discovery: Arc<Discovery>,
    enrollment: Option<Arc<Enrollment>>,
}

fn routes(desk: Arc<Desk>, web: Site) -> Router {
    let router = Router::new()
        .route("/api/bootstrap", get(bootstrap))
        .route("/api/printers/{name}", get(capabilities))
        .route("/api/printers/{name}/layout", get(layout))
        .route("/api/discovery", post(discover_printers))
        .route("/api/discovery/{id}/add", post(begin_printer_add))
        .route("/api/printer-add/{id}", get(printer_add_status))
        .route("/api/printer-add/{id}/claim", post(claim_printer_add))
        .route("/api/printer-add/{id}/complete", post(complete_printer_add))
        .route("/api/purge", post(purge))
        .route("/api/isolated", get(isolated))
        .route("/printers/{name}/{job}", post(crate::ipp::handle))
        .route("/api/jobs", get(jobs).post(submit))
        .route("/api/jobs/{id}/{action}", post(job_action))
        .route(
            "/api/settings",
            get(settings).put(save_settings).patch(save_default),
        )
        .route("/api/sharing", put(save_share))
        .route("/api/q5/calibrate", post(calibrate_q5))
        .route("/printers/{name}", post(crate::ipp::handle));
    web.attach(router)
        .layer(DefaultBodyLimit::max(MAX_FILE + 256 * 1024))
        .layer(middleware::from_fn(check_host))
        .with_state(desk)
}

#[derive(Debug)]
pub(crate) struct ApiError(StatusCode, String);
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}
impl From<io::Error> for ApiError {
    fn from(error: io::Error) -> Self {
        Self(StatusCode::BAD_REQUEST, error.to_string())
    }
}
fn bad(message: impl Into<String>) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, message.into())
}
fn forbidden() -> ApiError {
    ApiError(
        StatusCode::FORBIDDEN,
        "此操作需要在打印主机的本机工作台完成。".into(),
    )
}

async fn check_host(request: Request, next: Next) -> Response {
    let allowed = request
        .headers()
        .get(header::HOST)
        .and_then(|host| host.to_str().ok())
        .and_then(|host| host.parse::<axum::http::uri::Authority>().ok())
        .is_some_and(|authority| {
            let host = authority.host().trim_matches(['[', ']']);
            host.eq_ignore_ascii_case("localhost")
                || std::env::var("COMPUTERNAME").is_ok_and(|name| name.eq_ignore_ascii_case(host))
                || host.parse::<IpAddr>().is_ok_and(|address| match address {
                    IpAddr::V4(address) => {
                        address.is_private() || address.is_loopback() || address.is_link_local()
                    }
                    IpAddr::V6(address) => {
                        address.is_loopback()
                            || address.is_unique_local()
                            || address.is_unicast_link_local()
                    }
                })
        });
    if !allowed {
        return bad("请使用打印主机的局域网 IP 或本机地址。").into_response();
    }
    next.run(request).await
}

async fn system<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Api<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| bad("后台任务意外结束。"))?
        .map_err(Into::into)
}

fn valid_token(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}
fn owner(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .find_map(|part| {
            let value = part.trim().strip_prefix("print_hub=")?;
            valid_token(value).then(|| value.into())
        })
}
fn session(headers: &HeaderMap) -> Api<String> {
    owner(headers)
        .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "请重新打开打印工作台。".into()))
}
fn require_mutation(headers: &HeaderMap) -> Api<()> {
    if headers.get("x-print-hub").is_some_and(|value| value == "1") {
        Ok(())
    } else {
        Err(forbidden())
    }
}
fn local_browser_host(address: SocketAddr, headers: &HeaderMap) -> Option<&str> {
    if !address.ip().is_loopback()
        || [
            "forwarded",
            "x-forwarded-for",
            "x-forwarded-host",
            "x-real-ip",
        ]
        .iter()
        .any(|name| headers.contains_key(*name))
        || headers
            .get("sec-fetch-site")
            .is_some_and(|site| site != "same-origin")
    {
        return None;
    }
    let host = headers.get(header::HOST)?.to_str().ok()?;
    let authority = host.parse::<axum::http::uri::Authority>().ok()?;
    let name = authority.host().trim_matches(['[', ']']);
    (name.eq_ignore_ascii_case("localhost")
        || name.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()))
    .then_some(host)
}

fn local_browser(address: SocketAddr, headers: &HeaderMap) -> bool {
    local_browser_host(address, headers).is_some_and(|host| {
        headers.get(header::ORIGIN).is_none_or(|origin| {
            origin
                .to_str()
                .is_ok_and(|origin| origin.eq_ignore_ascii_case(&format!("http://{host}")))
        })
    })
}

fn require_local_read(address: SocketAddr, headers: &HeaderMap) -> Api<String> {
    if !local_browser(address, headers) {
        return Err(forbidden());
    }
    session(headers)
}

fn require_local_browser(address: SocketAddr, headers: &HeaderMap) -> Api<String> {
    if !headers.contains_key(header::ORIGIN) || !local_browser(address, headers) {
        return Err(forbidden());
    }
    require_mutation(headers)?;
    session(headers)
}

fn allowed(desk: &Desk, address: SocketAddr, printer: &str) -> bool {
    address.ip().is_loopback()
        || desk
            .store
            .settings()
            .shared
            .iter()
            .any(|name| name == printer)
}
pub(crate) async fn known_queue(desk: &Desk, address: SocketAddr, printer: &str) -> Api<()> {
    if !allowed(desk, address, printer)
        || !system(printing::list)
            .await?
            .iter()
            .any(|queue| queue.name == printer)
    {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "找不到已共享的 Windows 打印机。".into(),
        ));
    }
    Ok(())
}

async fn bootstrap(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Api<Response> {
    let config = desk.store.settings();
    let mut queues = system(printing::list).await?;
    queues.retain(|queue| allowed(&desk, address, &queue.name));
    let auto_single = config.default.is_none() && queues.len() == 1;
    let configured_default = config
        .default
        .filter(|name| queues.iter().any(|queue| &queue.name == name));
    let default = configured_default
        .clone()
        .or_else(|| auto_single.then(|| queues[0].name.clone()));
    let local_management = local_browser(address, &headers);
    let shared: Vec<_> = config
        .shared
        .into_iter()
        .filter(|name| queues.iter().any(|queue| &queue.name == name))
        .collect();
    let mut response = Json(
        json!({"visual_crop":true,"layout_v2":true,"driver_layout":true,"version":env!("CARGO_PKG_VERSION"),"queues":queues,"default":default,"local":address.ip().is_loopback(),
        "shared":shared, "lan_enabled":desk.lan,"lan_host":if desk.lan{lan_host()}else{None},
        "local_management":local_management, "recovery":if local_management {desk.store.recovery()} else {None},
        "configured_default":local_management.then_some(configured_default).flatten(),
        "local_sharing":local_management && desk.lan, "discovery":local_management,
        "inline_add":local_management && desk.enrollment.is_some()}),
    )
    .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if owner(&headers).is_none() {
        let session = store::token()?;
        let cookie =
            format!("print_hub={session}; HttpOnly; SameSite=Strict; Path=/; Max-Age=31536000");
        response.headers_mut().insert(
            header::SET_COOKIE,
            HeaderValue::from_str(&cookie).map_err(|_| bad("无法建立打印会话。"))?,
        );
    }
    Ok(response)
}

async fn discover_printers(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Api<Json<Scan>> {
    require_local_browser(address, &headers)?;
    Ok(Json(desk.discovery.clone().scan().await?))
}

async fn begin_printer_add(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Api<Json<Value>> {
    let owner = require_local_browser(address, &headers)?;
    let target = desk
        .discovery
        .target(&id)
        .ok_or_else(|| bad("请重新扫描，并选择可添加的在线打印机。"))?;
    let enrollment = desk
        .enrollment
        .clone()
        .ok_or_else(|| bad("本机添加组件尚未安装。"))?;
    let ticket = system(move || enrollment.begin(owner, target)).await?;
    Ok(Json(json!({ "id": ticket })))
}

async fn printer_add_status(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Api<Json<EnrollmentStatus>> {
    if !local_browser(address, &headers) {
        return Err(forbidden());
    }
    let owner = session(&headers)?;
    desk.enrollment
        .as_ref()
        .and_then(|enrollment| enrollment.status(&id, &owner))
        .map(Json)
        .ok_or_else(|| bad("找不到这次添加请求。"))
}

async fn claim_printer_add(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Api<StatusCode> {
    if !address.ip().is_loopback() || headers.contains_key(header::ORIGIN) {
        return Err(forbidden());
    }
    if desk
        .enrollment
        .as_ref()
        .is_some_and(|enrollment| enrollment.claim(&id))
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(bad("添加请求已过期或已开始。"))
    }
}

async fn complete_printer_add(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(completion): Json<Completion>,
) -> Api<StatusCode> {
    if !address.ip().is_loopback() || headers.contains_key(header::ORIGIN) {
        return Err(forbidden());
    }
    let added = completion.outcome == Outcome::Added;
    let enrollment = desk
        .enrollment
        .clone()
        .ok_or_else(|| bad("本机添加组件尚未安装。"))?;
    let original = enrollment
        .complete(&id, completion)
        .ok_or_else(|| bad("添加请求已结束。"))?;
    if added {
        let discovery = desk.discovery.clone();
        tokio::spawn(async move {
            let mut queue = None;
            for _ in 0..10 {
                if let Ok(current) = system(printing::list).await {
                    let mut new = current
                        .into_iter()
                        .filter(|queue| !original.contains(&queue.name));
                    if let Some(found) = new.next()
                        && new.next().is_none()
                    {
                        queue = Some(found.name);
                        break;
                    }
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            discovery.invalidate();
            enrollment.verify(&id, queue);
        });
    }
    Ok(StatusCode::NO_CONTENT)
}

fn lan_host() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    // UDP connect only selects a local interface. No datagram is sent.
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) if address.is_private() => Some(address),
        _ => None,
    }
}

async fn isolated(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Api<Json<Value>> {
    require_local_read(address, &headers)?;
    let (count, bytes) = system(move || desk.store.isolated()).await?;
    Ok(Json(json!({"count":count,"bytes":bytes})))
}

async fn purge(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Api<Json<Value>> {
    require_local_browser(address, &headers)?;
    let removed = system(move || desk.store.purge(0)).await?;
    Ok(Json(json!({"removed":removed})))
}

#[derive(Deserialize)]
struct Calibration {
    printer: String,
}
async fn calibrate_q5(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<Calibration>,
) -> Api<Json<Value>> {
    use crate::q5_usb::{CALIBRATE_GAP, Printer};
    require_local_browser(address, &headers)?;
    let name = request.printer;
    known_queue(&desk, address, &name).await?;
    let id = system(move || {
        let _exclusive = desk
            .q5_device
            .try_lock()
            .map_err(|_| io::Error::other("设备正在处理作业，请稍后校准。"))?;
        if desk.store.jobs("", true).iter().any(|job| {
            job.printer == name
                && matches!(
                    job.status,
                    Status::Receiving | Status::Queued | Status::Delivering
                )
        }) {
            return Err(io::Error::other("Q5 有待处理的作业，请等队列空闲再校准。"));
        }
        let printer = Printer::named(&name)?;
        let binding = printer.binding()?;
        if !binding.can_submit() || binding.jobs != 0 {
            return Err(io::Error::other(
                "请确认 Q5 已通过 USB 连接、已装纸，且 Windows 队列空闲。",
            ));
        }
        printer.submit("Print Hub - Q5 Gap Calibration", CALIBRATE_GAP, |_| Ok(()))
    })
    .await?;
    Ok(Json(json!({"windows_id": id})))
}

type Cache<T> = Arc<Mutex<std::collections::HashMap<String, DriverRead<T>>>>;
enum DriverRead<T> {
    Pending(tokio::sync::watch::Receiver<Option<std::result::Result<T, String>>>),
    Ready(std::time::Instant, Duration, T),
}
impl Desk {
    pub(crate) async fn read_caps(&self, name: String) -> Api<printing::Capabilities> {
        let queue = name.clone();
        let caps = Self::driver_read(
            &self.drivers,
            self.reads.clone(),
            name.clone(),
            Duration::from_secs(180),
            move || printing::driver_caps(&queue),
        )
        .await?;
        // Cache slow driver data, never a USB presence decision.
        if crate::q5_usb::is_usb_port(&caps.port) {
            return system(move || Ok(caps.with_presence(&name))).await;
        }
        Ok(caps)
    }

    async fn driver_read<T: Clone + Send + Sync + 'static>(
        drivers: &Arc<Semaphore>,
        reads: Cache<T>,
        key: String,
        timeout: Duration,
        read: impl FnOnce() -> io::Result<T> + Send + 'static,
    ) -> Api<T> {
        let busy = || {
            ApiError(
                StatusCode::SERVICE_UNAVAILABLE,
                "驱动正在响应，请稍后刷新。".into(),
            )
        };
        let mut rx = {
            let mut entries = reads.lock().unwrap();
            match entries.get(&key) {
                Some(DriverRead::Ready(at, ttl, caps)) if at.elapsed() < *ttl => {
                    return Ok(caps.clone());
                }
                Some(DriverRead::Pending(receiver)) if receiver.has_changed().is_ok() => {
                    receiver.clone()
                }
                _ => {
                    let permit = drivers.clone().try_acquire_owned().map_err(|_| busy())?;
                    entries.retain(|_, entry| match entry {
                        DriverRead::Ready(at, ttl, _) => at.elapsed() < *ttl,
                        DriverRead::Pending(rx) => rx.has_changed().is_ok(),
                    });
                    if entries.len() >= 64 {
                        return Err(busy());
                    }
                    let (tx, rx) = tokio::sync::watch::channel(None);
                    entries.insert(key.clone(), DriverRead::Pending(rx.clone()));
                    let cache = reads.clone();
                    // A slow WSD driver must not tie up a second blocking thread
                    // when another browser arrives or the first caller disconnects.
                    tokio::task::spawn_blocking(move || {
                        let _permit = permit;
                        let started = std::time::Instant::now();
                        let result = read().map_err(|e| e.to_string());
                        let ttl = Duration::from_secs(if started.elapsed().as_secs() >= 5 {
                            30
                        } else {
                            5
                        });
                        let mut entries = cache.lock().unwrap();
                        match &result {
                            Ok(value) => {
                                entries.insert(
                                    key,
                                    DriverRead::Ready(
                                        std::time::Instant::now(),
                                        ttl,
                                        value.clone(),
                                    ),
                                );
                            }
                            Err(_) => {
                                entries.remove(&key);
                            }
                        }
                        tx.send_replace(Some(result));
                    });
                    rx
                }
            }
        };
        tokio::time::timeout(timeout, rx.changed())
            .await
            .map_err(|_| busy())?
            .map_err(|_| busy())?;
        let result = rx.borrow().clone().ok_or_else(busy)?;
        result.map_err(bad)
    }
}

async fn layout(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    Path(name): Path<String>,
    Query(options): Query<Options>,
) -> Api<Json<printing::Layout>> {
    known_queue(&desk, address, &name).await?;
    let key = serde_json::to_string(&(&name, &options)).map_err(|_| bad("纸张设置无效"))?;
    Ok(Json(
        Desk::driver_read(
            &desk.drivers,
            desk.layouts.clone(),
            key,
            Duration::from_secs(9),
            move || printing::layout(&name, &options),
        )
        .await?,
    ))
}

async fn capabilities(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    Path(name): Path<String>,
    headers: HeaderMap,
) -> Api<Response> {
    known_queue(&desk, address, &name).await?;
    let read = desk.read_caps(name);
    if headers.get("prefer").is_some_and(|v| v == "respond-async") {
        return poll_driver(read, Duration::from_secs(4)).await;
    }
    Ok(Json(read.await?).into_response())
}

// The blocking driver task belongs to the cache. Dropping a short HTTP wait
// leaves the shared read running, including when the browser switches queues.
async fn poll_driver<T: serde::Serialize>(
    read: impl std::future::Future<Output = Api<T>>,
    limit: Duration,
) -> Api<Response> {
    match tokio::time::timeout(limit, read).await {
        Ok(result) => Ok(Json(result?).into_response()),
        Err(_) => Ok((
            StatusCode::ACCEPTED,
            [
                (header::RETRY_AFTER, "1"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            Json(json!({"pending":true})),
        )
            .into_response()),
    }
}

fn view(job: Job) -> Value {
    json!({"id":job.id,"filename":job.filename,"printer":job.printer,"status":job.status,
        "usage":job.usage,"pages":job.options.pages,"trial":job.options.trial,"nup":job.options.nup,"copies":job.copies,"windows_id":job.windows_id,"created":job.created,"error":job.error})
}

async fn jobs(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Api<Json<Vec<Value>>> {
    let who = session(&headers)?;
    Ok(Json(
        desk.store
            .jobs(&who, local_browser(address, &headers))
            .into_iter()
            .map(|job| {
                let exists = desk
                    .store
                    .document(&job.id)
                    .metadata()
                    .is_ok_and(|m| m.len() > 0);
                let receipt = (job.owner == who).then(|| job.request_id.clone());
                let mut v = view(job);
                v["request_id"] = json!(receipt);
                v["retained"] = json!(exists);
                v
            })
            .collect(),
    ))
}

#[derive(Deserialize)]
struct Submission {
    printer: String,
    request_id: String,
    copies: u16,
    options: Options,
}

async fn submit(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    mut form: Multipart,
) -> Api<Json<Value>> {
    require_mutation(&headers)?;
    let who = session(&headers)?;
    let _permit = desk.uploads.try_acquire().map_err(|_| {
        ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            "上传较多，请稍后重试。".into(),
        )
    })?;
    let mut config = None;
    let mut uploaded = None;
    while let Some(field) = form
        .next_field()
        .await
        .map_err(|error| bad(error.to_string()))?
    {
        match field.name() {
            Some("settings") if config.is_none() => {
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|error| bad(error.to_string()))?;
                if bytes.len() > 4096 {
                    return Err(bad("打印设置过大。"));
                }
                config = Some(
                    serde_json::from_slice::<Submission>(&bytes)
                        .map_err(|_| bad("打印设置无效。"))?,
                );
            }
            Some("file") if uploaded.is_none() => {
                let name: String = field
                    .file_name()
                    .unwrap_or("document")
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(120)
                    .collect();
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|error| bad(error.to_string()))?;
                uploaded = Some((
                    if name.is_empty() {
                        "document".into()
                    } else {
                        name
                    },
                    bytes,
                ));
            }
            _ => return Err(bad("未知或重复的上传字段。")),
        }
    }
    let settings = config.ok_or_else(|| bad("缺少打印设置。"))?;
    let (filename, bytes) = uploaded.ok_or_else(|| bad("未选择文件。"))?;
    if !request_id(&settings.request_id) {
        return Err(bad("份数或请求编号无效。"));
    }
    settings
        .options
        .validate_submission(&settings.printer, settings.copies)?;
    if !bytes.starts_with(b"%PDF-")
        && !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        && !bytes.starts_with(b"\xff\xd8\xff")
    {
        return Err(bad("请选择 PDF、PNG 或 JPEG 文件。"));
    }
    known_queue(&desk, address, &settings.printer).await?;
    let printer = settings.printer.clone();
    system(move || printing::check_usb(&printer)).await?;
    let job = Job {
        id: store::token()?,
        owner: who,
        request_id: settings.request_id,
        filename,
        printer: settings.printer,
        options: settings.options,
        copies: settings.copies,
        usage: None,
        status: Status::Queued,
        windows_id: None,
        created: store::now(),
        expires: None,
        error: None,
    };
    let work = Arc::clone(&desk);
    Ok(Json(view(
        system(move || work.store.add(job, &bytes)).await?,
    )))
}

fn request_id(value: &str) -> bool {
    (16..=64).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

#[derive(Default, Deserialize)]
struct JobAction {
    request_id: Option<String>,
}

async fn job_action(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    Path((id, action)): Path<(String, String)>,
    headers: HeaderMap,
    Json(input): Json<JobAction>,
) -> Api<Json<Value>> {
    require_mutation(&headers)?;
    let who = session(&headers)?;
    let local = headers.contains_key(header::ORIGIN) && local_browser(address, &headers);
    let job = desk
        .store
        .jobs(&who, local)
        .into_iter()
        .find(|job| job.id == id)
        .ok_or(ApiError(StatusCode::NOT_FOUND, "找不到打印任务。".into()))?;
    let updated = match action.as_str() {
        "reprint" => {
            let request_id = input
                .request_id
                .filter(|id| request_id(id))
                .ok_or_else(|| bad("缺少重打请求编号。"))?;
            if matches!(
                job.status,
                Status::Receiving | Status::Queued | Status::Held | Status::Delivering
            ) {
                return Err(bad("请等待原任务交付。"));
            }
            known_queue(&desk, address, &job.printer).await?;
            system(move || {
                printing::check_usb(&job.printer)?;
                let bytes = fs::read(desk.store.document(&job.id))?;
                let next = Job {
                    id: store::token()?,
                    owner: who,
                    request_id,
                    status: Status::Queued,
                    created: store::now(),
                    expires: None,
                    windows_id: None,
                    error: None,
                    usage: None,
                    ..job
                };
                desk.store.add(next, &bytes)
            })
            .await?
        }
        "cancel"
            if matches!(job.status, Status::HandedOff | Status::Uncertain)
                && job.windows_id.is_some() =>
        {
            system(move || {
                printing::cancel(&job.printer, job.windows_id.unwrap(), &job.title())?;
                desk.store.change(&job.id, |row| {
                    row.status = Status::Canceled;
                    row.error = None;
                    Ok(())
                })
            })
            .await?
        }
        "pause" | "resume" | "cancel" => {
            system(move || {
                if action == "resume" {
                    printing::check_usb(&job.printer)?;
                }
                desk.store.change(&id, |row| {
                    row.status = match (action.as_str(), row.status) {
                        ("pause", Status::Queued) => Status::Held,
                        ("resume", Status::Held) => Status::Queued,
                        ("cancel", Status::Receiving | Status::Queued | Status::Held) => {
                            Status::Canceled
                        }
                        _ => return Err(io::Error::other("作业当前状态无法执行此操作。")),
                    };
                    Ok(())
                })
            })
            .await?
        }
        _ => return Err(bad("未知作业操作。")),
    };
    Ok(Json(view(updated)))
}

async fn settings(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Api<Json<Settings>> {
    require_local_read(address, &headers)?;
    Ok(Json(desk.store.settings()))
}

async fn save_settings(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(mut config): Json<Settings>,
) -> Api<Json<Settings>> {
    require_local_browser(address, &headers)?;
    let queues: Vec<Queue> = system(printing::list).await?;
    config
        .normalize(&queues.iter().map(|q| q.name.as_str()).collect::<Vec<_>>())
        .map_err(bad)?;
    Ok(Json(system(move || desk.store.set_settings(config)).await?))
}

#[derive(Deserialize)]
struct DefaultPrinter {
    default: Option<String>,
}

async fn save_default(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<DefaultPrinter>,
) -> Api<Json<Settings>> {
    require_local_browser(address, &headers)?;
    if let Some(name) = &request.default {
        known_queue(&desk, address, name).await?;
    }
    Ok(Json(
        system(move || desk.store.set_default(request.default)).await?,
    ))
}

#[derive(Deserialize)]
struct ShareChange {
    printer: String,
    shared: bool,
}

async fn save_share(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<ShareChange>,
) -> Api<Json<Settings>> {
    require_local_browser(address, &headers)?;
    if request.shared {
        known_queue(&desk, address, &request.printer).await?;
    }
    Ok(Json(
        system(move || desk.store.set_shared(&request.printer, request.shared)).await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn polling_only_marks_a_pending_driver_as_accepted() {
        let response = poll_driver(std::future::pending::<Api<u8>>(), Duration::from_millis(1))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        assert_eq!(response.headers()[header::RETRY_AFTER], "1");
        let ok = poll_driver(async { Ok(1u8) }, Duration::from_secs(1))
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::OK);
        let err = poll_driver(
            async { Err::<u8, _>(bad("driver error")) },
            Duration::from_secs(1),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn slow_driver_survives_timeout_and_shares_one_read() {
        let permits = Arc::new(Semaphore::new(1));
        let cache: Cache<u8> = Default::default();
        let (release, wait) = std::sync::mpsc::channel();
        let first = Desk::driver_read(
            &permits,
            cache.clone(),
            "wsd".into(),
            Duration::from_millis(5),
            move || {
                wait.recv_timeout(Duration::from_secs(3)).unwrap();
                Ok(42)
            },
        )
        .await
        .unwrap_err();
        assert_eq!(first.0, StatusCode::SERVICE_UNAVAILABLE);
        let next = Desk::driver_read(
            &permits,
            cache.clone(),
            "wsd".into(),
            Duration::from_secs(2),
            || panic!("duplicate driver call"),
        );
        let (answer, ()) = tokio::join!(biased;next,async{release.send(()).unwrap()});
        assert_eq!(answer.unwrap(), 42);
        assert_eq!(
            Desk::driver_read(
                &permits,
                cache,
                "wsd".into(),
                Duration::from_secs(1),
                || panic!("expected cache hit")
            )
            .await
            .unwrap(),
            42
        );
    }

    #[test]
    fn host_management_requires_a_local_same_origin_session() {
        let localhost = "127.0.0.1:56000".parse().unwrap();
        let lan = "192.168.1.23:56000".parse().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8631"));
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("print_hub=0123456789abcdef0123456789abcdef"),
        );
        assert!(require_local_read(localhost, &headers).is_ok());
        assert!(require_local_read(lan, &headers).is_err());
        assert!(require_local_browser(localhost, &headers).is_err());
        headers.insert("x-print-hub", HeaderValue::from_static("1"));
        assert!(local_browser(localhost, &headers));
        assert!(require_local_browser(localhost, &headers).is_err());

        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://127.0.0.1:8631"),
        );
        assert!(require_local_browser(localhost, &headers).is_ok());
        assert!(require_local_browser(lan, &headers).is_err());
        headers.insert("sec-fetch-site", HeaderValue::from_static("cross-site"));
        assert!(require_local_browser(localhost, &headers).is_err());
        headers.remove("sec-fetch-site");
        headers.insert("x-forwarded-for", HeaderValue::from_static("192.168.1.23"));
        assert!(require_local_browser(localhost, &headers).is_err());
        headers.remove("x-forwarded-for");

        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://127.0.0.1:8632"),
        );
        assert!(require_local_browser(localhost, &headers).is_err());
        headers.insert(header::HOST, HeaderValue::from_static("192.168.1.23:8631"));
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://192.168.1.23:8631"),
        );
        assert!(require_local_browser(localhost, &headers).is_err());
    }
}
