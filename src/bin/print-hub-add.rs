#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
#[path = "print-hub/enrollment_client.rs"]
mod enrollment_client;

#[cfg(windows)]
#[path = "support/printer_cim.rs"]
mod printer_cim;
#[cfg(windows)]
#[path = "support/win.rs"]
mod win;

#[cfg(windows)]
mod windows {
    use super::enrollment_client::{Completion, Outcome, Target, Ticket};
    use super::{printer_cim, win};
    use std::{
        fs,
        io::{self, BufRead, BufReader, Write},
        net::{SocketAddr, TcpStream},
        time::{Duration, SystemTime, UNIX_EPOCH},
    };
    use windows_sys::Win32::UI::Shell::{CSIDL_COMMON_APPDATA, IsUserAnAdmin};

    pub fn run() -> io::Result<()> {
        let uri = std::env::args().nth(1).unwrap_or_default();
        let elevated = uri == "--retry";
        let value = if elevated {
            if unsafe { IsUserAnAdmin() } == 0 {
                return Err(io::Error::other("需要管理员权限"));
            }
            std::env::args().nth(2).unwrap_or_default()
        } else {
            uri.strip_prefix("printhub-add://")
                .unwrap_or_default()
                .trim_end_matches('/')
                .to_owned()
        };
        let id = value.as_str();
        if id.len() != 32 || !id.bytes().all(|v| v.is_ascii_hexdigit()) {
            return Err(io::Error::other("Invalid printer request"));
        }
        let root = win::folder(CSIDL_COMMON_APPDATA)?.join("PrintHub");
        let dir = root.join("printer-add");
        let ticket_path = if elevated {
            dir.join(format!("claimed-{id}"))
        } else {
            dir.join(id)
        };
        let bytes = fs::read(&ticket_path)?;
        let ticket: Ticket = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let grace = if elevated { 150 } else { 0 };
        if ticket.expires.saturating_add(grace) < now || ticket.expires.saturating_sub(now) > 120 {
            return Err(io::Error::other("Expired printer request"));
        }
        if elevated {
            // Consume before invoking the provider, including failure cases.
            fs::remove_file(ticket_path)?;
            let rc = printer_cim::add(&ticket.target)
                .err()
                .map(|e| e.code().0)
                .unwrap_or(0);
            std::process::exit(rc)
        }
        send(ticket.port, id, "claim", "")?;
        let completion = install(id, &ticket.target).unwrap_or_else(|error| Completion {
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

    fn permission_error(code: u32) -> bool {
        matches!(code, 5 | 740 | 0x80070005 | 0x800702e4 | 0x80041003)
    }

    fn install(id: &str, target: &Target) -> io::Result<Completion> {
        let outcome = match printer_cim::add(target) {
            Ok(()) => Outcome::Added,
            Err(err)
                if permission_error(err.code().0 as u32) && unsafe { IsUserAnAdmin() } == 0 =>
            {
                match win::elevate(&format!("--retry {id}")) {
                    Ok(0) => Outcome::Added,
                    Ok(code) => {
                        return Err(io::Error::other(format!(
                            "Windows 添加打印机失败 (0x{code:08X})"
                        )));
                    }
                    Err(e) if e.raw_os_error() == Some(1223) => Outcome::Canceled,
                    Err(e) => return Err(e),
                }
            }
            Err(err) => return Err(io::Error::other(err.to_string())),
        };
        Ok(Completion {
            outcome,
            message: String::new(),
        })
    }

    #[test]
    fn only_permission_errors_request_elevation() {
        for code in [5, 740, 0x80070005, 0x80041003, 0x800702e4] {
            assert!(permission_error(code))
        }
        for code in [0, 1223, 0x80041002, 0x80004005] {
            assert!(!permission_error(code))
        }
    }
}

fn main() {
    #[cfg(windows)]
    if windows::run().is_err() {
        std::process::exit(1);
    }
}
