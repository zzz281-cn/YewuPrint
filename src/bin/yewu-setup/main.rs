#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
#[path = "../support/host.rs"]
mod host;
#[cfg(windows)]
mod machine;
#[cfg(windows)]
mod online;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
#[path = "../support/win.rs"]
mod win;
#[cfg(windows)]
use anyhow::{Context, Result, bail, ensure};
#[cfg(windows)]
use std::{
    env, fs,
    path::{Path, PathBuf},
    ptr::null_mut,
};
#[cfg(windows)]
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
#[cfg(windows)]
use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::*};

#[cfg(windows)]
const SERVICE_KEY: &str = r"SYSTEM\CurrentControlSet\Services\PrintHub";
#[cfg(windows)]
fn dialog(msg: &str, style: u32) -> i32 {
    unsafe {
        MessageBoxW(
            null_mut(),
            win::wide(msg).as_ptr(),
            win::wide(concat!("页坞打印  ·  ", env!("CARGO_PKG_VERSION"))).as_ptr(),
            style | MB_SETFOREGROUND,
        )
    }
}

#[cfg(windows)]
fn port() -> Result<u16> {
    let p = LOCAL_MACHINE
        .open(SERVICE_KEY)?
        .get_u32("YewuPort")?
        .try_into()?;
    ensure!(p != 0, "无效的服务端口");
    Ok(p)
}

#[cfg(windows)]
#[derive(Clone, Debug, Default)]
struct Options {
    action: String,
    worker: bool,
    local: Option<bool>,
    port: Option<u16>,
    purge: bool,
    keep_previous: bool,
}
#[cfg(windows)]
impl Options {
    fn parse(args: impl Iterator<Item = String>) -> Result<Self> {
        let mut opt = Self::default();
        for v in args {
            match v.as_str() {
                "install" | "rollback" | "uninstall" | "update" | "check" | "verify"
                    if opt.action.is_empty() =>
                {
                    opt.action = v
                }
                "--keep-previous" => opt.keep_previous = true,
                "--worker" => opt.worker = true,
                "--local" | "--lan" if opt.local.is_none() => opt.local = Some(v == "--local"),
                "--purge" => opt.purge = true,
                _ if v.starts_with("--port=") && opt.port.is_none() => {
                    let p = v[7..].parse::<u16>()?;
                    ensure!(p > 0, "端口无效");
                    opt.port = Some(p)
                }
                _ => bail!("不支持的参数 {v}"),
            }
        }
        if opt.action.is_empty() {
            opt.action = "install".into();
        }
        ensure!(
            !opt.keep_previous || opt.action == "install",
            "仅升级可保留更早版本"
        );
        ensure!(!opt.purge || opt.action == "uninstall", "仅卸载可清除数据");
        ensure!(
            !opt.worker || matches!(opt.action.as_str(), "install" | "rollback" | "uninstall"),
            "操作无效"
        );
        Ok(opt)
    }
    fn worker_args(&self) -> String {
        let mut s = format!("{} --worker", self.action);
        if let Some(p) = self.port {
            s.push_str(&format!(" --port={p}"))
        }
        if let Some(local) = self.local {
            s.push_str(if local { " --local" } else { " --lan" })
        }
        if self.keep_previous {
            s.push_str(" --keep-previous");
        }
        if self.purge {
            s.push_str(" --purge")
        }
        s
    }
}

#[cfg(windows)]
fn entries(root: &Path, remove: bool) -> Result<()> {
    let key = r"Software\Classes\printhub-add";
    let command = format!(r#""{}" "%1""#, root.join("PrintHubAdd.exe").display());
    let sub = format!(r"{key}\shell\open\command");
    let existing = CURRENT_USER.open(&sub).and_then(|k| k.get_string("")).ok();
    if remove {
        if existing.as_ref() == Some(&command) {
            CURRENT_USER
                .options()
                .write()
                .read()
                .open(r"Software\Classes")?
                .remove_tree("printhub-add")?;
        }
    } else {
        ensure!(
            existing.as_ref().is_none_or(|s| s == &command),
            "添加打印机协议已被其他程序使用"
        );
        let protocol = CURRENT_USER.create(key)?;
        protocol.set_string("", "URL:Print Hub Add Printer")?;
        protocol.set_string("URL Protocol", "")?;
        CURRENT_USER.create(sub)?.set_string("", &command)?;
    }
    let desktop = win::folder(CSIDL_DESKTOPDIRECTORY)?;
    let directory = win::folder(CSIDL_LOCAL_APPDATA)?.join("PrintHub");
    let icon = directory.join("yewu-print.ico");
    let tag = format!("IconFile={}", icon.display());
    if !remove {
        fs::create_dir_all(&directory)?;
        platform::plain(&directory)?;
        if icon.try_exists()? {
            platform::plain(&icon)?;
        }
        fs::write(&icon, include_bytes!("../../../yewu-print.ico"))?;
    }
    for name in ["页坞打印.url", "页坞打印（本机）.url"] {
        let file = desktop.join(name);
        let exists = file.try_exists()?;
        if exists {
            platform::plain(&file)?;
            let bytes = fs::read(&file)?;
            let text = String::from_utf16_lossy(
                &bytes
                    .chunks_exact(2)
                    .map(|v| u16::from_le_bytes([v[0], v[1]]))
                    .collect::<Vec<_>>(),
            );
            if !text.lines().any(|v| v == tag) {
                continue;
            }
        }
        if remove {
            if exists {
                fs::remove_file(file)?
            }
        } else {
            let text = format!(
                "\u{feff}[InternetShortcut]\r\nURL=http://127.0.0.1:{}/\r\n{tag}\r\nIconIndex=0\r\n",
                port()?
            );
            let mut out = fs::OpenOptions::new()
                .write(true)
                .truncate(exists)
                .create_new(!exists)
                .open(file)?;
            std::io::Write::write_all(
                &mut out,
                &text
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes)
                    .collect::<Vec<_>>(),
            )?;
            return Ok(());
        }
    }
    if remove {
        if icon.try_exists()? {
            platform::plain(&icon)?;
            fs::remove_file(icon)?;
        }
        Ok(())
    } else {
        bail!("桌面快捷方式名称已被占用")
    }
}

#[cfg(windows)]
fn run() -> Result<()> {
    let mut opt = Options::parse(env::args().skip(1))?;
    let source = env::current_exe()?.parent().unwrap().to_owned();
    let root = win::folder(CSIDL_COMMON_APPDATA)?.join("PrintHub");
    if opt.action == "verify" {
        return machine::validate(&source, false).map(|_| ());
    }
    if opt.action == "check" {
        return online::check(opt.port.map_or_else(port, Ok)?);
    }
    if opt.action == "update" {
        return online::update();
    }
    let remove = opt.action == "uninstall";
    if !opt.worker {
        let msg = match opt.action.as_str() {
            "uninstall" => "卸载页坞打印？\n\n将移除服务和本用户的快捷方式，保留 Windows 打印机。",
            "rollback" => "回退到上一版页坞打印？\n\n将重启服务并保留任务与设置。",
            _ => {
                machine::validate(&source, false)?;
                match opt.local {
                    Some(true) => "安装页坞打印并仅允许本机访问？",
                    Some(false) => "安装页坞打印并启用专用网络的局域网访问？",
                    None => {
                        "安装或升级页坞打印？\n\n首次安装允许专用网络的本地子网访问。升级会保留原有网络设置。\n请先处理完打印队列中的任务。"
                    }
                }
            }
        };
        if opt.action == "install"
            && opt.local.is_none()
            && LOCAL_MACHINE.open(SERVICE_KEY).is_err()
        {
            opt.local = Some(
                match dialog(
                    "首次安装，是否允许局域网打印？\n\n选择「是」允许专用网络的本地子网访问。\n选择「否」仅允许本机访问。",
                    MB_YESNOCANCEL | MB_ICONQUESTION,
                ) {
                    IDYES => false,
                    IDNO => true,
                    _ => return Ok(()),
                },
            );
        } else if dialog(msg, MB_OKCANCEL | MB_ICONINFORMATION) != IDOK {
            return Ok(());
        }
        if remove {
            match dialog(
                "同时永久清除任务与设置？\n\n选择「否」保留数据。",
                MB_YESNOCANCEL | MB_ICONWARNING | MB_DEFBUTTON2,
            ) {
                IDYES => opt.purge = true,
                IDNO => opt.purge = false,
                _ => return Ok(()),
            }
        }
    }
    if unsafe { IsUserAnAdmin() } == 0 {
        ensure!(!opt.worker, "未获得管理员权限");
        if win::elevate(&opt.worker_args())? != 0 {
            std::process::exit(1)
        }
    } else {
        machine::apply(&root, &source, &opt)?;
    }
    if !opt.worker {
        if let Err(e) = entries(&root, remove) {
            dialog(
                &format!("服务操作已完成，但用户快捷方式或协议处理失败。\n{e:#}"),
                MB_ICONWARNING,
            );
        }
        if remove {
            dialog("已卸载页坞打印。", MB_ICONINFORMATION);
        } else {
            let url = format!("http://127.0.0.1:{}/", port()?);
            if dialog(
                &format!("页坞打印已就绪。\n{url}\n\n打开工作台？"),
                MB_YESNO | MB_ICONINFORMATION,
            ) == IDYES
            {
                win::open(&url)
            }
        }
    }
    Ok(())
}

fn main() {
    #[cfg(windows)]
    if let Err(e) = run() {
        if !env::args().any(|a| a == "verify") {
            dialog(&format!("操作未完成\n\n{e:#}"), MB_ICONERROR);
        }
        std::process::exit(1)
    }
}
#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn arguments() {
        let parse = |s: &str| Options::parse(s.split_ascii_whitespace().map(str::to_owned));
        for s in [
            "install --port=0",
            "--local --lan",
            "rollback --purge",
            "check --worker",
            "update install",
            "foo",
        ] {
            assert!(parse(s).is_err());
        }
        let opts = parse("install --local --port=9090").unwrap();
        let worker = parse(&opts.worker_args()).unwrap();
        assert_eq!(worker.local, Some(true));
        assert_eq!(worker.port, Some(9090));
        assert!(worker.worker);
    }
}
