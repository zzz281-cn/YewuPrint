use super::*;
use platform::{Firewall, plain, protect};
use std::{
    net::SocketAddrV4,
    thread::sleep,
    time::{Duration, Instant},
};
use windows_service::{
    service::{ServiceAccess, ServiceState},
    service_manager::{ServiceManager, ServiceManagerAccess},
};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, OPEN_ALWAYS};
const ITEMS: [&str; 4] = ["print-hub.exe", "PrintHubAdd.exe", "web", "listen.txt"];

fn valid_backup(id: &str) -> bool {
    id.strip_prefix("rollback-")
        .is_some_and(|s| s.len() == 32 && s.bytes().all(|v| v.is_ascii_hexdigit()))
}
fn idle(path: &Path) -> Result<()> {
    let file = path.join("data/desk.json");
    if file.try_exists()? {
        plain(&file)?;
        let desk: serde_json::Value = serde_json::from_slice(&fs::read(file)?)?;
        let jobs = desk["jobs"].as_array().context("无法核对打印任务")?;
        ensure!(
            !jobs.iter().any(|j| matches!(
                j["status"].as_str(),
                Some("receiving" | "queued" | "held" | "delivering")
            )),
            "请先处理完打印队列中的任务"
        );
    }
    Ok(())
}
fn tree(p: &Path) -> Result<()> {
    plain(p)?;
    if p.is_dir() {
        for entry in fs::read_dir(p)? {
            tree(&entry?.path())?;
        }
    }
    Ok(())
}
pub fn validate(dir: &Path, rollback: bool) -> Result<String> {
    plain(dir)?;
    for item in [
        "print-hub.exe",
        if rollback {
            "PrintHubAdd.exe"
        } else {
            "print-hub-add.exe"
        },
    ] {
        let path = dir.join(item);
        plain(&path)?;
        ensure!(
            path.is_file() && path.metadata()?.len() > 0,
            "缺少程序 {item}"
        );
    }
    tree(&dir.join("web"))?;
    let html = fs::read_to_string(dir.join("web/index.html"))?;
    let version = if rollback {
        plain(&dir.join("version.txt"))?;
        fs::read_to_string(dir.join("version.txt"))?
            .trim()
            .to_owned()
    } else {
        env!("CARGO_PKG_VERSION").to_owned()
    };
    online::version(&version)?;
    ensure!(
        html.contains(&format!("yewu-{version}\"")),
        "网页与服务版本不匹配"
    );
    let assets = dir.join("web/assets");
    ensure!(
        assets.is_dir() && fs::read_dir(&assets)?.next().is_some(),
        "网页资源不完整"
    );
    for name in html.split('"').filter_map(|s| s.strip_prefix("./assets/")) {
        ensure!(
            !name.contains(['\\', '/', ':']) && assets.join(name).is_file(),
            "网页资源缺失 {name}"
        );
    }
    if online::version(&version)?[0] >= 3 {
        // Vite emits the WASM and worker references in JS, not index.html.
        let files = fs::read_dir(&assets)?.collect::<std::io::Result<Vec<_>>>()?;
        let entry = files
            .iter()
            .find(|f| {
                let name = f.file_name();
                let name = name.to_string_lossy();
                name.starts_with("index-") && name.ends_with(".js") && html.contains(name.as_ref())
            })
            .context("找不到网页入口脚本")?;
        let script = fs::read_to_string(entry.path())?;
        for (prefix, suffix) in [
            ("print_core-", ".wasm"),
            ("photo-worker-", ".js"),
            ("documents-", ".js"),
        ] {
            let file = files
                .iter()
                .find(|f| {
                    let name = f.file_name();
                    let name = name.to_string_lossy();
                    name.starts_with(prefix)
                        && name.ends_with(suffix)
                        && script.contains(name.as_ref())
                })
                .with_context(|| format!("网页组件缺失 {prefix}*{suffix}"))?;
            if prefix == "documents-" || prefix == "photo-worker-" {
                let (start, ext) = if prefix == "documents-" {
                    ("pdf.worker.min-", ".mjs")
                } else {
                    ("geometry-", ".js")
                };
                let body = fs::read_to_string(file.path())?;
                ensure!(
                    files.iter().any(|f| {
                        let name = f.file_name();
                        let name = name.to_string_lossy();
                        name.starts_with(start)
                            && name.ends_with(ext)
                            && body.contains(name.as_ref())
                            && f.path().is_file()
                    }),
                    "网页组件缺失 {start}*{ext}"
                );
            }
            if suffix == ".wasm" {
                use std::io::Read;
                let mut bytes = [0; 8];
                fs::File::open(file.path())?.read_exact(&mut bytes)?;
                ensure!(&bytes == b"\0asm\x01\0\0\0", "WASM 文件无效");
            }
        }
    }
    Ok(version)
}
fn sc(verb: &str, args: &[&str]) -> Result<()> {
    let output = platform::system("sc.exe")?
        .args([verb, "PrintHub"])
        .args(args)
        .output()?;
    ensure!(
        output.status.success(),
        "Windows 服务操作 {verb} 失败 {:?}",
        output.status.code()
    );
    Ok(())
}
fn state() -> Result<ServiceState> {
    let scm = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    Ok(scm
        .open_service("PrintHub", ServiceAccess::QUERY_STATUS)?
        .query_status()?
        .current_state)
}
fn running(start: bool) -> Result<()> {
    let target = if start {
        ServiceState::Running
    } else {
        ServiceState::Stopped
    };
    let current = state()?;
    if current == target {
        return Ok(());
    }
    if !matches!(
        (start, current),
        (false, ServiceState::StopPending) | (true, ServiceState::StartPending)
    ) {
        sc(if start { "start" } else { "stop" }, &[])?;
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    while state()? != target {
        ensure!(Instant::now() < deadline, "等待服务状态变化超时");
        sleep(Duration::from_millis(200));
    }
    Ok(())
}
fn listener(input: &str) -> Result<(bool, u16)> {
    let addr = input.trim().parse::<SocketAddrV4>()?;
    ensure!(
        addr.port() > 0 && matches!(addr.ip().octets(), [127, 0, 0, 1] | [0, 0, 0, 0]),
        "原来的监听配置无效"
    );
    Ok((addr.ip().is_loopback(), addr.port()))
}
fn fresh(dir: &Path, prefix: &str) -> Result<PathBuf> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| anyhow::anyhow!("无法生成安装目录名"))?;
    let p = dir.join(format!("{prefix}-{:032x}", u128::from_le_bytes(random)));
    fs::create_dir(&p)?;
    Ok(p)
}

struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        if tree(&self.0).is_ok() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
struct Lock(HANDLE);
impl Drop for Lock {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

fn stage(from: &Path, to: &Path, rollback: bool, local: bool, port: u16) -> Result<()> {
    fs::copy(from.join("print-hub.exe"), to.join("print-hub.exe"))?;
    let helper = to.join("PrintHubAdd.exe");
    fs::copy(
        from.join(if rollback {
            "PrintHubAdd.exe"
        } else {
            "print-hub-add.exe"
        }),
        &helper,
    )?;
    protect(&helper, "helper")?;
    let site = to.join("web");
    fs::create_dir(&site)?;
    fs::create_dir(site.join("assets"))?;
    fs::copy(from.join("web/index.html"), site.join("index.html"))?;
    for file in fs::read_dir(from.join("web/assets"))? {
        let file = file?;
        ensure!(file.file_type()?.is_file(), "网页资源目录结构异常");
        fs::copy(file.path(), site.join("assets").join(file.file_name()))?;
    }
    let host = if local { "127.0.0.1" } else { "0.0.0.0" };
    fs::write(to.join("listen.txt"), format!("{host}:{port}"))?;
    Ok(())
}

// Rename on the same volume. Track both halves so a failed rename can be undone.
#[derive(Default)]
struct Swap(Vec<(PathBuf, PathBuf)>);
impl Swap {
    fn move_to(&mut self, from: PathBuf, to: PathBuf) -> Result<()> {
        fs::rename(&from, &to).with_context(|| format!("无法替换 {}", from.display()))?;
        self.0.push((from, to));
        Ok(())
    }
    fn replace(&mut self, root: &Path, stage: &Path, backup: &Path) -> Result<()> {
        for name in ITEMS {
            let path = root.join(name);
            if path.try_exists()? {
                self.move_to(path.clone(), backup.join(name))?;
            }
            self.move_to(stage.join(name), path)?;
        }
        Ok(())
    }
    fn restore(&mut self) -> Result<()> {
        for (old, new) in self.0.iter().rev() {
            fs::rename(new, old)?;
        }
        Ok(())
    }
}

pub fn apply(root: &Path, source: &Path, opt: &Options) -> Result<()> {
    let image = format!("\"{}\" service", root.join("print-hub.exe").display());
    let existing = match LOCAL_MACHINE.open(SERVICE_KEY) {
        Ok(k) => {
            ensure!(
                k.get_string("ImagePath")?.eq_ignore_ascii_case(&image),
                "同名服务路径不匹配"
            );
            true
        }
        Err(e) if e.code().0 as u32 == 0x80070002 => false,
        Err(e) => return Err(e.into()),
    };
    let rollback = opt.action == "rollback";
    let removing = opt.action == "uninstall";
    ensure!(existing || (!removing && !rollback), "找不到已安装的服务");
    if !root.try_exists()? {
        fs::create_dir(root)?;
    } else {
        plain(root)?;
        platform::trusted_owner(root)?;
    }
    protect(root, "root")?;
    if root.join("setup.lock").try_exists()? {
        plain(&root.join("setup.lock"))?;
    }
    let handle = unsafe {
        CreateFileW(
            win::wide(root.join("setup.lock")).as_ptr(),
            0x40000000,
            0,
            std::ptr::null(),
            OPEN_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    ensure!(
        handle as isize != -1,
        "另一项安装操作正在进行，或目录不可写"
    );
    let _lock = Lock(handle);
    for name in ITEMS
        .into_iter()
        .chain(["data", "previous.txt", "printer-add", "web-root.txt"])
    {
        let p = root.join(name);
        if p.try_exists()? {
            tree(&p)?;
        }
    }
    let pointer = root.join("previous.txt");
    let previous = fs::read_to_string(&pointer)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|s| valid_backup(s));
    let old = if existing {
        idle(root)?;
        listener(&fs::read_to_string(root.join("listen.txt"))?)?
    } else {
        (false, 8631)
    };
    let was_running = existing && state()? == ServiceState::Running;
    if removing {
        let mut names = Vec::new();
        for entry in fs::read_dir(root)? {
            let path = entry?.path();
            let name = path.file_name().unwrap().to_string_lossy();
            if ITEMS.contains(&name.as_ref())
                || matches!(
                    name.as_ref(),
                    "web-root.txt" | "previous.txt" | "printer-add"
                )
                || valid_backup(&name)
                || (name == "data" && opt.purge)
            {
                tree(&path)?;
                names.push(path)
            }
        }
        let fw = Firewall::new(root)?;
        running(false)?;
        if let Err(err) = idle(root) {
            if was_running {
                running(true)?;
            }
            return Err(err);
        }
        if let Err(err) = fw.set(None).and_then(|_| sc("delete", &[])) {
            fw.restore()?;
            if was_running {
                running(true)?
            }
            return Err(err);
        }
        for path in names {
            if path.is_dir() {
                fs::remove_dir_all(path)?
            } else {
                fs::remove_file(path)?
            }
        }
        return Ok(());
    }
    let from = if rollback {
        root.join(previous.as_ref().context("没有可用的回退版本")?)
    } else {
        source.to_path_buf()
    };
    if rollback {
        tree(&from)?;
        platform::trusted_owner(&from)?;
    }
    let expected = validate(&from, rollback)?;
    let old_version = if existing {
        let html = fs::read_to_string(root.join("web/index.html"))?;
        let v = html
            .split_once("yewu-")
            .context("找不到原网页版本")?
            .1
            .split('"')
            .next()
            .unwrap();
        online::version(v)?;
        Some(v.to_string())
    } else {
        None
    };
    let local = opt.local.unwrap_or(old.0);
    let port = opt.port.unwrap_or(old.1);
    for (folder, kind) in [("data", "data"), ("printer-add", "requests")] {
        let p = root.join(folder);
        if !p.try_exists()? {
            fs::create_dir(&p)?;
        }
        protect(&p, kind)?;
    }
    let staging = Folder(fresh(root, "stage")?);
    stage(&from, &staging.0, rollback, local, port)?;
    let fw = if !existing || opt.local.is_some() || port != old.1 {
        Some(Firewall::new(root)?)
    } else {
        None
    };
    let backup = fresh(root, "rollback")?;
    protect(&backup, "backup")?;
    if let Some(v) = &old_version {
        fs::write(backup.join("version.txt"), v)?;
    }
    let mut swap = Swap::default();
    let mut created = false;
    let mut network = false;
    let mut started = false;
    let keep = old_version.as_ref().is_some_and(|v| v != &expected);
    let result = (|| -> Result<()> {
        if existing {
            running(false)?;
            idle(root)?;
        }
        swap.replace(root, &staging.0, &backup)?;
        if !existing {
            sc(
                "create",
                &[
                    "binPath=",
                    &image,
                    "start=",
                    "auto",
                    "obj=",
                    r"NT AUTHORITY\LocalService",
                    "depend=",
                    "Spooler",
                ],
            )?;
            created = true;
            sc(
                "failure",
                &[
                    "reset=",
                    "86400",
                    "actions=",
                    "restart/5000/restart/15000/restart/60000",
                ],
            )?;
            sc("failureflag", &["1"])?;
        }
        if let Some(fw) = &fw {
            network = true;
            fw.set((!local).then_some(port))?;
        }
        started = true;
        running(true)?;
        let health = online::bootstrap(port)?;
        ensure!(health["version"] == expected, "服务版本检查失败");
        LOCAL_MACHINE
            .options()
            .write()
            .open(SERVICE_KEY)?
            .set_u32("YewuPort", port.into())?;
        if keep {
            let tmp = staging.0.join("previous.txt");
            fs::write(
                &tmp,
                backup.file_name().unwrap().to_string_lossy().as_bytes(),
            )?;
            fs::rename(tmp, &pointer)?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        let recover = (|| -> Result<()> {
            if started {
                running(false)?;
            }
            if created {
                sc("delete", &[])?;
            }
            swap.restore()?;
            if network {
                fw.as_ref().unwrap().restore()?;
            }
            if existing {
                LOCAL_MACHINE
                    .options()
                    .write()
                    .open(SERVICE_KEY)?
                    .set_u32("YewuPort", old.1.into())?;
            }
            if was_running {
                running(true)?;
            }
            Ok(())
        })();
        if let Err(r) = recover {
            bail!(
                "{e:#}\n自动恢复未完成，保留备份 {}：{r:#}",
                backup.display()
            )
        }
        drop(Folder(backup));
        return Err(e);
    }
    if !keep {
        drop(Folder(backup));
    } else if !opt.keep_previous
        && let Some(id) = previous
    {
        let p = root.join(id);
        if tree(&p).is_ok()
            && p.join("version.txt").is_file()
            && fs::read_dir(&p).is_ok_and(|mut files| {
                files.all(|f| {
                    f.is_ok_and(|v| {
                        v.file_name() == "version.txt" || ITEMS.iter().any(|n| v.file_name() == *n)
                    })
                })
            })
        {
            drop(Folder(p));
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verify_requires_matching_worker_and_wasm() -> Result<()> {
        let tree = Folder(fresh(&env::temp_dir(), "yewu-assets")?);
        let root = &tree.0;
        let assets = root.join("web/assets");
        fs::create_dir_all(&assets)?;
        for name in ["print-hub.exe", "print-hub-add.exe"] {
            fs::write(root.join(name), "fixture")?;
        }
        fs::write(
            root.join("web/index.html"),
            format!(
                r#"<meta content="yewu-{}"><script src="./assets/index-001.js">"#,
                env!("CARGO_PKG_VERSION")
            ),
        )?;
        fs::write(
            assets.join("index-001.js"),
            "print_core-a.wasm photo-worker-a.js documents-a.js",
        )?;
        fs::write(assets.join("documents-a.js"), "pdf.worker.min-a.mjs")?;
        fs::write(assets.join("pdf.worker.min-a.mjs"), "pdf")?;
        fs::write(assets.join("photo-worker-a.js"), "geometry-a.js")?;
        fs::write(assets.join("print_core-a.wasm"), b"\0asm\x01\0\0\0")?;
        assert!(validate(root, false).is_err());
        fs::write(assets.join("geometry-a.js"), "geometry")?;
        validate(root, false)?;
        fs::write(assets.join("print_core-a.wasm"), "broken")?;
        assert!(validate(root, false).is_err());
        Ok(())
    }
    #[test]
    fn network_and_backup() {
        assert!(valid_backup(&format!("rollback-{}", "a".repeat(32))));
        assert!(!valid_backup("rollback-../data"));
        assert_eq!(listener("127.0.0.1:9091").unwrap(), (true, 9091));
        assert!(listener("1.2.3.4:22").is_err());
        assert!(listener("0.0.0.0:0").is_err());
    }
    #[test]
    fn interrupted_swap_preserves_originals() -> Result<()> {
        let temp = Folder(fresh(&env::temp_dir(), "yewu-test")?);
        let root = &temp.0;
        let stage = fresh(root, "stage")?;
        let backup = fresh(root, "rollback")?;
        for n in ITEMS {
            fs::write(root.join(n), "previous")?;
            if n != "listen.txt" {
                fs::write(stage.join(n), "new")?;
            }
        }
        let mut swap = Swap::default();
        assert!(swap.replace(root, &stage, &backup).is_err());
        swap.restore()?;
        for n in ITEMS {
            assert_eq!(fs::read_to_string(root.join(n))?, "previous");
        }
        fs::create_dir(root.join("data"))?;
        fs::write(
            root.join("data/desk.json"),
            r#"{"jobs":[{"status":"held"}]}"#,
        )?;
        assert!(idle(root).is_err());
        Ok(())
    }
}
