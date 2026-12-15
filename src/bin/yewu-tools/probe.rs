//! Register the optional Q5 probe on explicit administrator request.
//! Registration alone never starts it, calibrates the printer or sends a job.
use super::{files, host, win};
use anyhow::{Result, bail, ensure};
use std::{fs, path::Path};
use windows_registry::LOCAL_MACHINE;
use windows_sys::Win32::UI::Shell::{CSIDL_COMMON_APPDATA, IsUserAnAdmin};

const SERVICE: &str = "PrintHubQ5Probe";
const EXE: &str = "print-hub-q5.exe";
// SYSTEM and Administrators can dispatch custom service controls. Authenticated
// users can only query status and configuration.
const POLICY: &str = "D:(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)(A;;CCLCSWLORC;;;AU)";

fn sc(action: &str, args: &[&str]) -> Result<()> {
    let code = host::system("sc.exe")?
        .args([action, SERVICE])
        .args(args)
        .status()?;
    ensure!(
        code.success(),
        "注册验证服务时 {action} 失败，返回码 {:?}",
        code.code()
    );
    Ok(())
}
fn service_exists() -> Result<bool> {
    match LOCAL_MACHINE.open(format!(r"SYSTEM\CurrentControlSet\Services\{SERVICE}")) {
        Ok(_) => Ok(true),
        Err(e) if e.code().0 as u32 == 0x80070002 => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn check_source(source: &Path, dir: &Path, registered: bool) -> Result<()> {
    ensure!(
        source
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case(EXE)),
        "请选择 {EXE}"
    );
    files::windows_x64(source)?;
    ensure!(
        !registered && !dir.try_exists()?,
        "验证服务或数据目录已存在。为保留原有记录，未执行安装。"
    );
    Ok(())
}

fn create(source: &Path, root: &Path) -> Result<()> {
    fs::create_dir(root)?;
    let data = root.join("data");
    let installed = root.join(EXE);
    let mut registered = false;
    let result = (|| -> Result<()> {
        host::protect(root, "probe")?;
        fs::create_dir(&data)?;
        host::protect(&data, "probe-data")?;
        files::copy_new(source, &installed)?;
        ensure!(
            files::file_hash(&installed)? == files::file_hash(source)?,
            "验证程序复制后校验不一致"
        );
        let image = format!("\"{}\" service", installed.display());
        sc(
            "create",
            &[
                "binPath=",
                &image,
                "start=",
                "demand",
                "obj=",
                r"NT AUTHORITY\LocalService",
                "depend=",
                "Spooler",
            ],
        )?;
        registered = true;
        sc("sdset", &[POLICY])
    })();
    if let Err(e) = result {
        if registered && let Err(cleanup) = sc("delete", &[]) {
            bail!(
                "{e:#}\n清理验证服务注册失败，已保留目录 {}，{cleanup:#}",
                root.display()
            )
        }
        // Do not recursively remove a directory where a probe log may exist.
        if host::plain(root).is_ok() {
            if files::regular(&installed).is_ok() {
                let _ = fs::remove_file(&installed);
            }
            let _ = fs::remove_dir(&data);
            let _ = fs::remove_dir(root);
        }
        return Err(e);
    }
    Ok(())
}

pub fn register(source: &Path, check: bool) -> Result<()> {
    let root = win::folder(CSIDL_COMMON_APPDATA)?.join(SERVICE);
    check_source(source, &root, service_exists()?)?;
    if check {
        println!("验证程序可用，未更改系统。目标目录 {}", root.display());
        return Ok(());
    }
    ensure!(
        unsafe { IsUserAnAdmin() } != 0,
        "注册验证服务需要管理员权限，请在管理员终端执行。"
    );
    create(source, &root)?;
    println!(
        "已注册手动启动的 {SERVICE}。日志目录 {}",
        root.join("data").display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn existing_records_block_probe_install() -> Result<()> {
        let test = files::Stage::new(&std::env::temp_dir())?;
        let probe = test.0.join(EXE);
        files::copy_new(&std::env::current_exe()?, &probe)?;
        let dir = test.0.join("records");
        check_source(&probe, &dir, false)?;
        assert!(check_source(&probe, &dir, true).is_err());
        fs::create_dir(&dir)?;
        fs::write(dir.join("probe.log"), "preserve")?;
        assert!(check_source(&probe, &dir, false).is_err());
        assert_eq!(fs::read_to_string(dir.join("probe.log"))?, "preserve");
        assert!(check_source(&test.0.join("wrong.exe"), &dir, false).is_err());
        Ok(())
    }
}
