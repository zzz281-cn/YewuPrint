use crate::{enrollment_client::Target, printing, q5_usb, store};
use mdns_sd::{ResolvedService, ServiceDaemon, ServiceEvent};
use serde::Serialize;
use std::{
    collections::HashMap,
    io,
    net::{IpAddr, UdpSocket},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Devices::{
        DeviceAndDriverInstallation::{
            CM_Get_DevNode_PropertyW, CM_LOCATE_DEVNODE_PHANTOM, CM_Locate_DevNodeW, CR_SUCCESS,
        },
        Properties::{
            DEVPKEY_Device_BusReportedDeviceDesc, DEVPKEY_Device_DeviceDesc,
            DEVPKEY_Device_FriendlyName, DEVPROP_TYPE_STRING,
        },
    },
    Graphics::Printing::{
        PRINTER_STATUS_OFFLINE, PRINTER_STATUS_PRINTING, PRINTER_STATUS_PROCESSING,
        PRINTER_STATUS_SERVER_OFFLINE, PRINTER_STATUS_WAITING,
    },
};

const SERVICE_TYPES: [&str; 2] = ["_ipps._tcp.local.", "_ipp._tcp.local."];
const SCAN_TIME: Duration = Duration::from_millis(3200);
const MAX_RESULTS: usize = 64;

#[derive(Clone, Serialize)]
pub struct Device {
    id: String,
    name: String,
    source: &'static str,
    state: &'static str,
    pub queue: Option<String>,
    detail: String,
    can_add: bool,
    #[serde(skip_serializing)]
    target: Option<Target>,
}

#[derive(Clone, Default, Serialize)]
pub struct Scan {
    pub devices: Vec<Device>,
    notes: Vec<&'static str>,
}

pub struct Discovery {
    latest: Mutex<Option<(Instant, Scan)>>,
    previous_network: Mutex<HashMap<String, (Instant, Network)>>,
    running: Arc<tokio::sync::Semaphore>,
}

impl Discovery {
    pub fn new() -> Self {
        Self {
            latest: Mutex::new(None),
            previous_network: Mutex::new(HashMap::new()),
            running: Arc::new(tokio::sync::Semaphore::new(1)),
        }
    }

    pub fn invalidate(&self) {
        *self.latest.lock().unwrap() = None;
    }

    pub async fn scan(self: Arc<Self>) -> io::Result<Scan> {
        let slot = self
            .running
            .clone()
            .acquire_owned()
            .await
            .map_err(io::Error::other)?;
        if let Some((_, scan)) = self
            .latest
            .lock()
            .unwrap()
            .as_ref()
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(4))
        {
            return Ok(scan.clone());
        }
        tokio::task::spawn_blocking(move || {
            let _slot = slot;
            let scan = self.scan_devices()?;
            *self.latest.lock().unwrap() = Some((Instant::now(), scan.clone()));
            Ok(scan)
        })
        .await
        .map_err(io::Error::other)?
    }

    pub fn target(&self, id: &str) -> Option<Target> {
        let latest = self.latest.lock().unwrap();
        let (_, scan) = latest
            .as_ref()
            .filter(|(time, _)| time.elapsed() < Duration::from_secs(180))?;
        let device = scan.devices.iter().find(|device| device.id == id)?;
        if device.queue.is_some() || device.state != "online" {
            return None;
        }
        device.target.clone()
    }

    fn scan_devices(&self) -> io::Result<Scan> {
        let mut scan = Scan::default();
        let usb = match usb_devices() {
            Ok(devices) => devices,
            Err(_) => {
                scan.notes.push("无法读取 Windows 的 USB 设备列表。");
                Vec::new()
            }
        };
        let networks = match discover_network() {
            Ok(devices) => devices,
            Err(_) => {
                scan.notes.push("局域网通告监听暂不可用。");
                HashMap::new()
            }
        };
        let mut remembered = self.previous_network.lock().unwrap();
        remembered.retain(|_, (seen, _)| seen.elapsed() < Duration::from_secs(1800));
        let now = Instant::now();
        remembered.retain(|key, (_, old)| {
            !key.starts_with("wsd:")
                || !networks.values().any(|new| {
                    new.url.is_some() && old.addresses.iter().any(|ip| new.addresses.contains(ip))
                })
        });
        remembered.extend(
            networks
                .iter()
                .map(|(key, printer)| (key.clone(), (now, printer.clone()))),
        );
        if remembered.len() > MAX_RESULTS {
            remembered.retain(|_, (seen, _)| *seen == now);
        }

        let mut used_usb = Vec::new();
        let mut used_network = Vec::new();
        for queue in printing::list()?.into_iter().take(MAX_RESULTS) {
            let link = printing::queue_link(&queue.name).ok();
            let port = link.as_ref().map(|link| link.port.as_str()).unwrap_or("");
            let usb_match = usb.iter().find(|device| {
                device
                    .port
                    .as_deref()
                    .is_some_and(|usb_port| usb_port.eq_ignore_ascii_case(port))
            });
            let network_match = remembered
                .iter()
                .find(|(_, (_, device))| device.matches_port(port));
            let (source, mut state) = if let Some(device) = usb_match {
                used_usb.push(device.id.as_str());
                ("USB", if device.present { "online" } else { "offline" })
            } else if let Some((key, _)) = network_match {
                used_network.push(key.as_str());
                (
                    "LAN",
                    if networks.contains_key(key) {
                        "online"
                    } else {
                        "unconfirmed"
                    },
                )
            } else if q5_usb::is_usb_port(port) {
                ("USB", "unconfirmed")
            } else if port.starts_with("WSD-")
                || port.starts_with("IP_")
                || port
                    .split(':')
                    .next()
                    .is_some_and(|address| address.parse::<std::net::Ipv4Addr>().is_ok())
            {
                ("LAN", "unconfirmed")
            } else {
                ("Windows", "unconfirmed")
            };
            if let Some(link) = link.as_ref() {
                if link.work_offline
                    || link.status & (PRINTER_STATUS_OFFLINE | PRINTER_STATUS_SERVER_OFFLINE) != 0
                {
                    state = "offline";
                } else if state == "unconfirmed"
                    && link.status
                        & (PRINTER_STATUS_PRINTING
                            | PRINTER_STATUS_PROCESSING
                            | PRINTER_STATUS_WAITING)
                        != 0
                {
                    state = "online";
                }
            }
            scan.devices.push(Device {
                id: store::token()?,
                name: queue.name.clone(),
                source,
                state,
                queue: Some(queue.name),
                detail: port.into(),
                can_add: false,
                target: None,
            });
        }
        let drivers = printing::installed_drivers().unwrap_or_default();
        for device in usb
            .iter()
            .filter(|device| !used_usb.contains(&device.id.as_str()))
            .take(MAX_RESULTS)
        {
            let target = device
                .port
                .as_ref()
                .filter(|_| device.present)
                .and_then(|port| {
                    let driver = drivers
                        .iter()
                        .find(|driver| driver.eq_ignore_ascii_case(&device.name))?;
                    Some(Target::Usb {
                        name: device.name.clone(),
                        port: port.clone(),
                        driver: driver.clone(),
                    })
                });
            scan.devices.push(Device {
                id: store::token()?,
                name: device.name.clone(),
                source: "USB",
                state: if device.present { "online" } else { "offline" },
                queue: None,
                detail: device.port.clone().unwrap_or_default(),
                can_add: target.is_some(),
                target,
            });
        }
        for (key, (_, device)) in remembered
            .iter()
            .filter(|(key, _)| !used_network.contains(&key.as_str()))
        {
            let target = device
                .url
                .as_ref()
                .map(|url| Target::Ipp { url: url.clone() })
                .or_else(|| {
                    device
                        .wsd_id
                        .as_ref()
                        .map(|id| Target::Wsd { id: id.clone() })
                });
            scan.devices.push(Device {
                id: store::token()?,
                name: device.name.clone(),
                source: "LAN",
                state: if networks.contains_key(key) {
                    "online"
                } else {
                    "unconfirmed"
                },
                queue: None,
                detail: device.detail.clone(),
                can_add: networks.contains_key(key) && target.is_some(),
                target,
            });
        }
        scan.devices.sort_by(|a, b| {
            a.queue
                .is_none()
                .cmp(&b.queue.is_none())
                .then(a.name.cmp(&b.name))
        });
        Ok(scan)
    }
}

struct UsbDevice {
    id: String,
    name: String,
    port: Option<String>,
    present: bool,
}

fn usb_devices() -> io::Result<Vec<UsbDevice>> {
    let present = q5_usb::usb_printer_ids(true)?;
    let mut known = q5_usb::usb_printer_ids(false)?;
    known.extend(present.iter().cloned());
    known.sort();
    known.dedup();
    Ok(known
        .into_iter()
        .take(MAX_RESULTS)
        .map(|id| {
            let port = id
                .rsplit_once('&')
                .map(|(_, port)| port.to_ascii_uppercase())
                .filter(|port| q5_usb::is_usb_port(port));
            UsbDevice {
                present: present.contains(&id),
                name: usb_name(&id),
                port,
                id,
            }
        })
        .collect())
}

fn usb_name(id: &str) -> String {
    let wide: Vec<u16> = id.encode_utf16().chain([0]).collect();
    let mut node = 0;
    if unsafe { CM_Locate_DevNodeW(&mut node, wide.as_ptr(), CM_LOCATE_DEVNODE_PHANTOM) }
        == CR_SUCCESS
    {
        for key in [
            DEVPKEY_Device_BusReportedDeviceDesc,
            DEVPKEY_Device_FriendlyName,
            DEVPKEY_Device_DeviceDesc,
        ] {
            let mut buf = [0u16; 256];
            let mut bytes = size_of_val(&buf) as u32;
            let mut kind = 0;
            let status = unsafe {
                CM_Get_DevNode_PropertyW(
                    node,
                    &key,
                    &mut kind,
                    buf.as_mut_ptr().cast(),
                    &mut bytes,
                    0,
                )
            };
            if status == CR_SUCCESS && kind == DEVPROP_TYPE_STRING {
                let name = String::from_utf16_lossy(
                    buf.split(|unit| *unit == 0).next().unwrap_or_default(),
                );
                if !name.trim().is_empty()
                    && !["USB Printing Support", "USB 打印支持"].contains(&name.as_str())
                {
                    return name.trim().to_owned();
                }
            }
        }
    }
    id.split('\\')
        .nth(1)
        .unwrap_or("USB 打印机")
        .replace('_', " ")
}

#[derive(Clone)]
struct Network {
    name: String,
    host: String,
    addresses: Vec<String>,
    detail: String,
    url: Option<String>,
    wsd_id: Option<String>,
}

impl Network {
    fn matches_port(&self, port: &str) -> bool {
        let plain = port.strip_prefix("IP_").unwrap_or(port);
        let address = plain.split(':').next().unwrap_or(plain);
        plain.eq_ignore_ascii_case(&self.host)
            || self
                .addresses
                .iter()
                .any(|known| known.eq_ignore_ascii_case(address))
            || self.wsd_id.as_ref().is_some_and(|id| {
                port.strip_prefix("WSD-").is_some_and(|port_id| {
                    port_id.trim_matches(['{', '}']).eq_ignore_ascii_case(id)
                })
            })
            || self
                .url
                .as_ref()
                .is_some_and(|url| url.eq_ignore_ascii_case(plain))
    }
}

fn discover_network() -> io::Result<HashMap<String, Network>> {
    thread::scope(|scope| {
        let wsd = scope.spawn(discover_wsd);
        let mdns = discover_mdns();
        let wsd = wsd
            .join()
            .map_err(|_| io::Error::other("WSD scan stopped unexpectedly"))?;
        match (mdns, wsd) {
            (Ok(mut printers), Ok(devices)) => {
                for (key, device) in devices {
                    if printers.len() < MAX_RESULTS
                        && !printers.values().any(|printer| {
                            device
                                .addresses
                                .iter()
                                .any(|ip| printer.addresses.contains(ip))
                        })
                    {
                        printers.insert(key, device);
                    }
                }
                Ok(printers)
            }
            (Ok(printers), Err(_)) | (Err(_), Ok(printers)) => Ok(printers),
            (Err(error), Err(_)) => Err(error),
        }
    })
}

fn discover_mdns() -> io::Result<HashMap<String, Network>> {
    let daemon = ServiceDaemon::new().map_err(io::Error::other)?;
    let results = (|| {
        let listeners = SERVICE_TYPES
            .into_iter()
            .filter_map(|kind| daemon.browse(kind).ok())
            .collect::<Vec<_>>();
        if listeners.is_empty() {
            return Err(io::Error::other("mDNS browse unavailable"));
        }
        let mut discovered = HashMap::new();
        let end = Instant::now() + SCAN_TIME;
        while Instant::now() < end {
            for listener in &listeners {
                for event in listener.try_iter().take(MAX_RESULTS) {
                    if let ServiceEvent::ServiceResolved(info) = event
                        && let Some((key, device)) = network_device(&info)
                        && (discovered.contains_key(&key) || discovered.len() < MAX_RESULTS)
                    {
                        let slot = discovered.entry(key).or_insert_with(|| device.clone());
                        if slot.url.is_none()
                            || device
                                .url
                                .as_ref()
                                .is_some_and(|url| url.starts_with("ipps://"))
                        {
                            *slot = device;
                        }
                    }
                }
            }
            thread::sleep(Duration::from_millis(50));
        }
        Ok(discovered)
    })();
    if let Ok(done) = daemon.shutdown() {
        let _ = done.recv_timeout(Duration::from_millis(500));
    }
    results
}

fn network_device(info: &ResolvedService) -> Option<(String, Network)> {
    let full = info.get_fullname();
    let kind = SERVICE_TYPES
        .iter()
        .find(|kind| full.to_ascii_lowercase().ends_with(**kind))?;
    let instance = full.get(..full.len().checked_sub(kind.len() + 1)?)?;
    let host = info
        .get_hostname()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if instance.is_empty() || host.is_empty() || info.get_addresses().is_empty() {
        return None;
    }
    let addresses: Vec<_> = info
        .get_addresses_v4()
        .into_iter()
        .filter(|address| address.is_private() || address.is_link_local())
        .map(|address| address.to_string())
        .collect();
    let secure = *kind == SERVICE_TYPES[0];
    let name = instance
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect::<String>();
    let path = info
        .get_property_val_str("rp")
        .unwrap_or("ipp/print")
        .trim_start_matches('/');
    let endpoint = if secure {
        host.as_str()
    } else {
        addresses.first().map_or(host.as_str(), String::as_str)
    };
    let url = build_url(secure, endpoint, info.get_port(), path);
    let key = format!("{}|{}|{}", name.to_lowercase(), host, path);
    let detail = format!("{} · {}", if secure { "IPPS" } else { "IPP" }, endpoint);
    Some((
        key,
        Network {
            name,
            host,
            addresses,
            detail,
            url,
            wsd_id: None,
        },
    ))
}

const WSD: &str = "http://schemas.xmlsoap.org/ws/2005/04/discovery";
const ADDRESSING: &str = "http://schemas.xmlsoap.org/ws/2004/08/addressing";
const WS_PRINT: &str = "http://schemas.microsoft.com/windows/2006/08/wdp/print";

fn discover_wsd() -> io::Result<HashMap<String, Network>> {
    let token = store::token()?;
    let id = format!(
        "urn:uuid:{}-{}-{}-{}-{}",
        &token[..8],
        &token[8..12],
        &token[12..16],
        &token[16..20],
        &token[20..]
    );
    let probe = format!(
        r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" xmlns:a="{ADDRESSING}" xmlns:d="{WSD}" xmlns:p="{WS_PRINT}"><s:Header><a:Action>{WSD}/Probe</a:Action><a:MessageID>{id}</a:MessageID><a:To>urn:schemas-xmlsoap-org:ws:2005:04:discovery</a:To></s:Header><s:Body><d:Probe><d:Types>p:PrintDeviceType</d:Types></d:Probe></s:Body></s:Envelope>"#
    );
    let sock = UdpSocket::bind(("0.0.0.0", 0))?;
    sock.set_multicast_ttl_v4(1)?;
    sock.set_read_timeout(Some(Duration::from_millis(120)))?;
    sock.send_to(probe.as_bytes(), "239.255.255.250:3702")?;
    let mut buf = [0u8; 16 * 1024];
    let mut printers = HashMap::new();
    let until = Instant::now() + Duration::from_millis(2200);
    while Instant::now() < until && printers.len() < MAX_RESULTS {
        match sock.recv_from(&mut buf) {
            Ok((count, source)) => {
                if let IpAddr::V4(ip) = source.ip()
                    && (ip.is_private() || ip.is_link_local())
                    && let Ok(message) = std::str::from_utf8(&buf[..count])
                    && let Some(device_id) = wsd_response(message, &id)
                {
                    let address = ip.to_string();
                    printers.insert(
                        format!("wsd:{device_id}"),
                        Network {
                            name: format!("WSD 打印机（{address}）"),
                            host: address.clone(),
                            addresses: vec![address.clone()],
                            detail: format!("WSD · {address}"),
                            url: None,
                            wsd_id: Some(device_id),
                        },
                    );
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(printers)
}

fn wsd_response(message: &str, request_id: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(message).ok()?;
    doc.descendants().find(|node| {
        node.has_tag_name((ADDRESSING, "RelatesTo")) && node.text() == Some(request_id)
    })?;
    let probe = doc
        .descendants()
        .find(|node| node.has_tag_name((WSD, "ProbeMatch")))?;
    let types = probe
        .children()
        .find(|node| node.has_tag_name((WSD, "Types")))?;
    if !types.text()?.split_ascii_whitespace().any(|name| {
        name.split_once(':').is_some_and(|(prefix, name)| {
            name == "PrintDeviceType" && types.lookup_namespace_uri(Some(prefix)) == Some(WS_PRINT)
        })
    }) {
        return None;
    }
    let address = probe
        .children()
        .find(|node| node.has_tag_name((ADDRESSING, "EndpointReference")))?
        .children()
        .find(|node| node.has_tag_name((ADDRESSING, "Address")))?
        .text()?
        .trim();
    let id = address
        .strip_prefix("urn:uuid:")
        .or_else(|| address.strip_prefix("uuid:"))?;
    (id.len() == 36
        && id
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-'))
    .then(|| id.to_ascii_lowercase())
}

fn build_url(secure: bool, host: &str, port: u16, path: &str) -> Option<String> {
    let allowed_host = host
        .parse::<std::net::Ipv4Addr>()
        .is_ok_and(|ip| ip.is_private() || ip.is_link_local())
        || host.ends_with(".local")
            && host
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-.".contains(&c));
    if !allowed_host
        || port == 0
        || path.len() > 255
        || !path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/._-~".contains(&c))
        || path.split('/').any(|part| matches!(part, "." | ".."))
    {
        return None;
    }
    Some(format!(
        "{}://{host}:{port}/{path}",
        if secure { "ipps" } else { "ipp" }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_local_printer_urls() {
        assert_eq!(
            build_url(false, "192.168.1.80", 631, "ipp/print").as_deref(),
            Some("ipp://192.168.1.80:631/ipp/print")
        );
        assert!(build_url(true, "printer.local", 443, "ipp/print").is_some());
        assert!(build_url(false, "203.0.113.5", 631, "ipp/print").is_none());
        assert!(build_url(false, "printer.local", 631, "ipp/../print").is_none());
        assert!(build_url(false, "printer.local", 631, "print&script").is_none());
    }

    #[test]
    fn wsd_accepts_only_a_printer_reply_to_this_scan() {
        let xml = format!(
            r#"<Reply xmlns:d="{WSD}" xmlns:a="{ADDRESSING}" xmlns:p="{WS_PRINT}"><a:RelatesTo>request-1</a:RelatesTo><d:ProbeMatch><a:EndpointReference><a:Address>urn:uuid:12345678-1234-1234-1234-123456789abc</a:Address></a:EndpointReference><d:Types>p:PrintDeviceType</d:Types></d:ProbeMatch></Reply>"#
        );
        assert_eq!(
            wsd_response(&xml, "request-1").as_deref(),
            Some("12345678-1234-1234-1234-123456789abc")
        );
        assert!(wsd_response(&xml, "request-2").is_none());
        assert!(
            wsd_response(
                &xml.replace("PrintDeviceType", "ScannerDeviceType"),
                "request-1"
            )
            .is_none()
        );
    }
}
