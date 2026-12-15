//! Developer operations. Normal installations only run YewuPrint-Setup.exe.
#[cfg(windows)]
mod files;
#[cfg(windows)]
#[path = "../support/host.rs"]
mod host;
#[cfg(windows)]
mod package;
#[cfg(windows)]
mod probe;
#[cfg(windows)]
mod site;
#[cfg(windows)]
#[path = "../support/win.rs"]
#[allow(dead_code)]
mod win;
#[cfg(windows)]
use anyhow::{Context, Result, bail, ensure};
#[cfg(windows)]
use std::{env, ffi::OsString, path::PathBuf};

#[cfg(windows)]
const HELP: &str = "yewu-tools package [--bin DIR] [--web DIR] [--out DIR] [--folder-only]
yewu-tools verify [--out DIR]
yewu-tools publish-web [--web DIR] [--target DIR] [--check]
yewu-tools install-probe [--exe FILE] [--check]

从仓库根目录运行。默认使用程序所在目录的 Release 程序和 web/dist。
--check 只核对条件，不写文件，不注册服务。";

#[cfg(windows)]
#[derive(Debug, PartialEq)]
enum Task {
    Package {
        bin: PathBuf,
        web: PathBuf,
        out: PathBuf,
        folder_only: bool,
    },
    Verify {
        out: PathBuf,
    },
    Publish {
        web: PathBuf,
        target: PathBuf,
        check: bool,
    },
    Probe {
        exe: PathBuf,
        check: bool,
    },
    Help,
}
#[cfg(windows)]
fn parse(args: impl IntoIterator<Item = OsString>, bin: PathBuf) -> Result<Task> {
    use std::collections::BTreeMap;
    let mut args = args.into_iter();
    let Some(command) = args.next() else {
        return Ok(Task::Help);
    };
    let mut paths = BTreeMap::new();
    let mut check = false;
    let mut folder_only = false;
    while let Some(flag) = args.next() {
        match flag.to_str() {
            Some("--check") if !check => check = true,
            Some("--folder-only") if !folder_only => folder_only = true,
            Some(f @ ("--bin" | "--web" | "--target" | "--exe" | "--out")) => {
                let path = args.next().context("缺少路径参数")?;
                ensure!(
                    !path.is_empty() && !path.to_string_lossy().starts_with("--"),
                    "请为 {f} 指定路径"
                );
                ensure!(
                    paths.insert(f.to_string(), PathBuf::from(path)).is_none(),
                    "参数重复 {f}"
                );
            }
            _ => bail!("未知或重复的参数 {}", flag.to_string_lossy()),
        }
    }
    let web = PathBuf::from("web/dist");
    let out = PathBuf::from("release");
    let task = match command.to_str() {
        Some("--help" | "-h") => Task::Help,
        Some("package") if !check => Task::Package {
            bin: paths.remove("--bin").unwrap_or(bin),
            web: paths.remove("--web").unwrap_or(web),
            out: paths.remove("--out").unwrap_or(out),
            folder_only,
        },
        Some("verify") if !check && !folder_only => Task::Verify {
            out: paths.remove("--out").unwrap_or(out),
        },
        Some("publish-web") if !folder_only => Task::Publish {
            web: paths.remove("--web").unwrap_or(web),
            target: paths
                .remove("--target")
                .unwrap_or_else(|| PathBuf::from("../正式网页")),
            check,
        },
        Some("install-probe") if !folder_only => Task::Probe {
            exe: paths
                .remove("--exe")
                .unwrap_or_else(|| bin.join("print-hub-q5.exe")),
            check,
        },
        _ => bail!("{HELP}"),
    };
    ensure!(paths.is_empty(), "此操作不接受参数 {:?}", paths.keys());
    Ok(task)
}

#[cfg(windows)]
fn main() -> Result<()> {
    let bin = env::current_exe()?
        .parent()
        .context("找不到可执行目录")?
        .to_owned();
    match parse(env::args_os().skip(1), bin)? {
        Task::Help => println!("{HELP}"),
        Task::Package {
            bin,
            web,
            out,
            folder_only,
        } => package::create(&bin, &web, &out, folder_only)?,
        Task::Verify { out } => package::verify(&out)?,
        Task::Publish { web, target, check } => site::publish(&web, &target, check)?,
        Task::Probe { exe, check } => probe::register(&exe, check)?,
    }
    Ok(())
}
#[cfg(not(windows))]
fn main() {
    eprintln!("仅支持 Windows x64 构建。")
}
#[cfg(all(windows, test))]
mod tests {
    use super::*;
    #[test]
    fn arguments_are_scoped_to_the_command() {
        let task = |args: &str| {
            parse(
                args.split_ascii_whitespace().map(OsString::from),
                "bin".into(),
            )
        };
        for args in [
            "publish-web --web",
            "package --web --out",
            "verify --exe test",
            "install-probe --check --check",
            "package --check",
            "publish-web --target test --target other",
        ] {
            assert!(task(args).is_err(), "{args}");
        }
        assert!(matches!(
            task("install-probe --check").unwrap(),
            Task::Probe { check: true, .. }
        ));
        assert!(matches!(
            task("publish-web --target demo --check").unwrap(),
            Task::Publish { check: true, .. }
        ));
    }
}
