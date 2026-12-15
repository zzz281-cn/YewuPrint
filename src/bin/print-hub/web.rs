use axum::{
    Extension, Router,
    extract::Path as RoutePath,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::{self, Read},
    os::windows::{ffi::OsStringExt, io::AsRawHandle},
    path::{Path, PathBuf},
    sync::Arc,
};
use tower_http::services::ServeDir;
use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;

const MAX_ASSET: u64 = 32 * 1024 * 1024;

pub enum Site {
    Installed(PathBuf),
    Published(Arc<PathBuf>),
}

impl Site {
    pub fn open(base: &Path) -> io::Result<Self> {
        match fs::read_to_string(base.join("web-root.txt")) {
            Ok(value) => {
                let root = Path::new(value.trim());
                if !root.is_absolute() {
                    return Err(io::Error::other("网页目录必须使用绝对路径。"));
                }
                // An older external UI must not mask the freshly installed bundle.
                if let Ok(root) = root.canonicalize()
                    && let Ok(file) = open_published(&root.join("index.html"))
                {
                    let mut index = String::new();
                    if file.take(MAX_ASSET).read_to_string(&mut index).is_ok()
                        && index.contains(concat!("yewu-", env!("CARGO_PKG_VERSION")))
                    {
                        return Ok(Self::Published(Arc::new(root)));
                    }
                }
                let bundled = base.join("web");
                if !bundled.join("index.html").is_file() {
                    return Err(io::Error::other("安装目录缺少网页文件"));
                }
                Ok(Self::Installed(bundled))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let root = base.join("web");
                if !root.join("index.html").is_file() {
                    return Err(io::Error::other("安装目录缺少网页文件 web/index.html。"));
                }
                Ok(Self::Installed(root))
            }
            Err(error) => Err(error),
        }
    }

    pub fn attach<S: Clone + Send + Sync + 'static>(self, router: Router<S>) -> Router<S> {
        match self {
            Self::Installed(root) => router.fallback_service(ServeDir::new(root)),
            Self::Published(root) => router.merge(
                Router::new()
                    .route("/", get(index))
                    .route("/index.html", get(index))
                    .route("/assets/{name}", get(asset))
                    .layer(Extension(root)),
            ),
        }
    }
}

async fn index(Extension(root): Extension<Arc<PathBuf>>) -> Response {
    published_response(root.join("index.html"), "text/html; charset=utf-8").await
}

async fn asset(
    Extension(root): Extension<Arc<PathBuf>>,
    RoutePath(name): RoutePath<String>,
) -> Response {
    if !name
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let content_type = match name.rsplit_once('.').map(|(_, extension)| extension) {
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("png") => "image/png",
        Some("svg") => "image/svg+xml",
        Some("webp") => "image/webp",
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    published_response(root.join("assets").join(name), content_type).await
}

async fn published_response(path: PathBuf, content_type: &'static str) -> Response {
    let bytes = tokio::task::spawn_blocking(move || {
        let mut bytes = Vec::new();
        open_published(&path)?
            .take(MAX_ASSET + 1)
            .read_to_end(&mut bytes)?;
        Ok::<_, io::Error>(bytes)
    })
    .await;
    match bytes {
        Ok(Ok(bytes)) if bytes.len() as u64 <= MAX_ASSET => (
            [
                (header::CONTENT_TYPE, content_type),
                (header::CACHE_CONTROL, "no-store"),
            ],
            bytes,
        )
            .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

fn open_published(path: &Path) -> io::Result<File> {
    let file = File::open(path)?;
    // Inspect the opened handle and read from that same handle. A linked file
    // or directory must not let the service serve files outside the web folder.
    let mut buffer = vec![0u16; 32768];
    let length = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle().cast(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            0,
        )
    } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(io::Error::other("无法确认网页文件位置。"));
    }
    if PathBuf::from(OsString::from_wide(&buffer[..length])) != path || !file.metadata()?.is_file()
    {
        return Err(io::Error::other("网页资源必须是发布目录中的普通文件。"));
    }
    Ok(file)
}
