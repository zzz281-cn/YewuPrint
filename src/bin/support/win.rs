use std::{
    ffi::OsStr,
    io,
    os::windows::ffi::OsStrExt,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, WAIT_OBJECT_0},
    System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
    UI::{Shell::*, WindowsAndMessaging::SW_HIDE},
};

pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(Some(0)).collect()
}

// Only fixed verbs, numbers and switches are passed across the UAC boundary.
pub fn elevate(args: &str) -> io::Result<u32> {
    let exe = wide(std::env::current_exe()?);
    let params = wide(args);
    let verb = wide("runas");
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: verb.as_ptr(),
        lpFile: exe.as_ptr(),
        lpParameters: params.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut info) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut code = 1;
        let ok = WaitForSingleObject(info.hProcess, INFINITE) == WAIT_OBJECT_0
            && GetExitCodeProcess(info.hProcess, &mut code) != 0;
        let err = io::Error::last_os_error();
        CloseHandle(info.hProcess);
        if ok { Ok(code) } else { Err(err) }
    }
}

pub fn folder(id: u32) -> io::Result<std::path::PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    let mut buf = [0u16; 260];
    let hr = unsafe { SHGetFolderPathW(null_mut(), id as i32, null_mut(), 0, buf.as_mut_ptr()) };
    if hr != 0 || buf[0] == 0 {
        return Err(io::Error::other(format!("Windows 目录不可用 {hr:x}")));
    }
    Ok(OsString::from_wide(&buf[..buf.iter().position(|&v| v == 0).unwrap_or(buf.len())]).into())
}
#[allow(dead_code)]
pub fn open(url: &str) {
    unsafe {
        ShellExecuteW(null_mut(), null(), wide(url).as_ptr(), null(), null(), 1);
    }
}
