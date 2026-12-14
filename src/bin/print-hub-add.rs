#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
#[path = "print-hub/enrollment_client.rs"]
mod enrollment_client;

#[cfg(windows)]
mod windows {
    use super::enrollment_client::{Completion, Outcome, Target, Ticket};
    use std::{
        ffi::OsString,
        fs,
        io::{self, BufRead, BufReader, Write},
        net::{SocketAddr, TcpStream},
        os::windows::{ffi::OsStringExt, process::CommandExt},
        path::PathBuf,
        process::Command,
        time::{Duration, SystemTime, UNIX_EPOCH},
    };
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

    pub fn run() -> io::Result<()> {
        let uri = std::env::args().nth(1).unwrap_or_default();
        let id = uri
            .strip_prefix("printhub-add://")
            .map(|raw| raw.trim_end_matches('/'))
            .filter(|id| id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .ok_or_else(|| io::Error::other("Invalid printer request"))?;
        let root = std::env::current_exe()?
            .parent()
            .ok_or_else(|| io::Error::other("Missing installation path"))?
            .to_owned();
        let bytes = fs::read(root.join("printer-add").join(id))?;
        let ticket: Ticket = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        if ticket.expires < now || ticket.expires.saturating_sub(now) > 120 {
            return Err(io::Error::other("Expired printer request"));
        }
        send(ticket.port, id, "claim", "")?;
        let completion = install(&ticket.target).unwrap_or_else(|error| Completion {
            outcome: Outcome::Failed,
            message: error.to_string(),
        });
        let json = serde_json::to_string(&completion).map_err(io::Error::other)?;
        send(ticket.port, id, "complete", &json)
    }

    fn send(port: u16, id: &str, action: &str, body: &str) -> io::Result<()> {
        let mut stream = TcpStream::connect_timeout(
            &SocketAddr::from(([127, 0, 0, 1], port)),
            Duration::from_secs(4),
        )?;
        stream.set_read_timeout(Some(Duration::from_secs(8)))?;
        stream.set_write_timeout(Some(Duration::from_secs(4)))?;
        write!(
            stream,
            "POST /api/printer-add/{id}/{action} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )?;
        let mut reply = String::new();
        BufReader::new(stream).read_line(&mut reply)?;
        if !reply.starts_with("HTTP/1.1 204 ") {
            return Err(io::Error::other("Print Hub did not accept the request"));
        }
        Ok(())
    }

    fn quoted(value: &str) -> String {
        format!("'{}'", value.replace('\'', "''"))
    }

    fn install(target: &Target) -> io::Result<Completion> {
        let action = match target {
            Target::Ipp { url } => format!(r"PrintManagement\Add-Printer -IppURL {}", quoted(url)),
            Target::Wsd { id } => {
                format!(r"PrintManagement\Add-Printer -DeviceUUID {}", quoted(id))
            }
            Target::Usb { name, port, driver } => format!(
                r"PrintManagement\Add-Printer -Name {} -PortName {} -DriverName {}",
                quoted(name),
                quoted(port),
                quoted(driver),
            ),
        };
        let code = script(&format!(
            r"$env:PSModulePath=Join-Path $PSHOME 'Modules'; Import-Module (Join-Path $PSHOME 'Modules\PrintManagement\PrintManagement.psd1') -ErrorAction Stop; {action}"
        ));
        let output = powershell(&format!("{code}\nexit (Invoke-PrinterStep)"))?;
        let outcome = match output.status.code() {
            Some(0) => Outcome::Added,
            Some(122) => Outcome::Canceled,
            _ => Outcome::Failed,
        };
        let message = String::from_utf8_lossy(&output.stdout)
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(240)
            .collect();
        Ok(Completion { outcome, message })
    }

    fn powershell(code: &str) -> io::Result<std::process::Output> {
        let mut buf = [0u16; 32768];
        let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if len == 0 || len >= buf.len() {
            return Err(io::Error::last_os_error());
        }
        let powershell = PathBuf::from(OsString::from_wide(&buf[..len]))
            .join("WindowsPowerShell/v1.0/powershell.exe");
        Command::new(powershell)
            .args(["-NoProfile", "-NonInteractive", "-Command", code])
            .creation_flags(0x08000000) // CREATE_NO_WINDOW
            .output()
    }

    fn script(action: &str) -> String {
        let action = quoted(&format!(
            "$ErrorActionPreference='Stop'; {action} | Out-Null"
        ));
        format!(
            r#"
[Console]::OutputEncoding=[Text.Encoding]::UTF8
function Invoke-PrinterStep {{
$action={action}
try {{ & ([ScriptBlock]::Create($action)); return 0 }}
catch {{
    $failure=$_
    $denied=$failure.Exception -is [UnauthorizedAccessException] -or
        $failure.Exception.HResult -in @(-2147024891,-2147024156) -or
        $failure.CategoryInfo.Category -eq 'PermissionDenied' -or
        $failure.FullyQualifiedErrorId -match '0x80070005|0x800702e4|AccessDenied'
    if (!$denied) {{ [Console]::WriteLine($failure.Exception.Message); return 1 }}
    $encoded=[Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes(
        ('try {{ ' + $action + '; exit 0 }} catch {{ exit 1 }}')))
    try {{
        $child=Start-Process -FilePath (Join-Path $PSHOME 'powershell.exe') -ArgumentList @(
            '-NoProfile','-NonInteractive','-EncodedCommand',$encoded) -Verb RunAs -WindowStyle Hidden -PassThru -Wait -ErrorAction Stop
        return $child.ExitCode
    }} catch {{
        if ($_.Exception.NativeErrorCode -eq 1223 -or $_.Exception.InnerException.NativeErrorCode -eq 1223) {{ return 122 }}
        [Console]::WriteLine($_.Exception.Message); return 1
    }}
}}
}}"#
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn asks_for_elevation_only_after_a_permission_error() {
            let action = script("Add-Printer -IppURL 'ipp://printer.local/ipp/print'");
            let mut code = format!(
                "{action}\nfunction Start-Process {{ $script:prompts++; [pscustomobject]@{{ExitCode=37}} }}\n"
            );
            for (mock, expected) in [
                (
                    "function Add-Printer { throw [InvalidOperationException]::new('test printer unavailable') }",
                    1,
                ),
                ("function Add-Printer { }", 0),
                (
                    "function Add-Printer { throw [UnauthorizedAccessException]::new('test access denied') }",
                    37,
                ),
            ] {
                let prompts = i32::from(expected == 37);
                code.push_str(&format!("{mock}\n$script:prompts=0\n$rc=Invoke-PrinterStep\nif ($rc -ne {expected} -or $script:prompts -ne {prompts}) {{throw 'unexpected outcome for {expected}'}}\n"));
            }
            code.push_str("[Console]::WriteLine('all outcomes checked'); exit 0");
            let start = std::time::Instant::now();
            let result = powershell(&code).unwrap();
            let stdout = String::from_utf8_lossy(&result.stdout);
            assert!(
                result.status.success() && stdout.contains("all outcomes checked"),
                "elapsed {:?}, {:?}, stdout {stdout}, stderr {}",
                start.elapsed(),
                result.status.code(),
                String::from_utf8_lossy(&result.stderr)
            );
        }
    }
}

fn main() {
    #[cfg(windows)]
    if windows::run().is_err() {
        std::process::exit(1);
    }
}
