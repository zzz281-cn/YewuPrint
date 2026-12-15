use crate::win;
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
    ptr::null_mut,
};
use std::{
    io,
    os::windows::{fs::MetadataExt, process::CommandExt},
    process::Command,
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{Authorization::*, *},
    System::SystemInformation::GetSystemDirectoryW,
};

pub fn plain(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path).with_context(|| path.display().to_string())?;
    ensure!(
        meta.file_attributes() & 0x400 == 0,
        "拒绝链接路径 {}",
        path.display()
    );
    Ok(())
}
pub fn system(name: &str) -> Result<Command> {
    let mut buf = [0u16; 32768];
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    ensure!(n > 0 && n < buf.len(), "无法定位 Windows 系统目录");
    let dir = PathBuf::from(String::from_utf16(&buf[..n])?);
    let mut cmd = Command::new(dir.join(name));
    cmd.current_dir(dir).creation_flags(0x08000000);
    Ok(cmd)
}

pub fn protect(path: &Path, kind: &str) -> Result<()> {
    plain(path)?;
    let rights = match kind {
        "probe" => "(A;OICI;FRFX;;;LS)(A;OICI;FRFX;;;BU)",
        "probe-data" => "(A;OICI;0x1301bf;;;LS)(A;OICI;FRFX;;;BU)",
        "data" => "(A;OICI;0x1301bf;;;LS)",
        "requests" => "(A;OICI;0x1301bf;;;LS)(A;OIIO;FRFX;;;IU)",
        "helper" => "(A;;FRFX;;;LS)(A;;FRFX;;;IU)",
        _ => "(A;OICI;FRFX;;;LS)",
    };
    let sddl = win::wide(format!("O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA){rights}"));
    let mut sd = null_mut();
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut sd,
            null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        let result = SetFileSecurityW(
            win::wide(path).as_ptr(),
            OWNER_SECURITY_INFORMATION
                | DACL_SECURITY_INFORMATION
                | PROTECTED_DACL_SECURITY_INFORMATION,
            sd,
        );
        let err = io::Error::last_os_error();
        LocalFree(sd);
        if result == 0 {
            return Err(err.into());
        }
    }
    Ok(())
}
