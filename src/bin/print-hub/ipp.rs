use crate::{
    app::{Desk, known_queue},
    document::MAX_FILE,
    printing::{self, Capabilities, Options, Paper, Scaling},
    store::{Job, Status, now, token},
};
use axum::{
    body::Bytes,
    extract::{ConnectInfo, Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use std::{net::SocketAddr, sync::Arc};

const OK: u16 = 0;
const BAD: u16 = 0x0400;
const NOT_FOUND: u16 = 0x0406;
const WRONG_FORMAT: u16 = 0x040a;
const UNSUPPORTED: u16 = 0x040b;
const MULTIPLE_DOCUMENTS: u16 = 0x0509;
const INTERNAL: u16 = 0x0500;
const BUSY: u16 = 0x0507;
const OPERATIONS: [u16; 8] = [2, 4, 5, 6, 8, 9, 10, 11];
const FORMATS: [&str; 4] = [
    "application/pdf",
    "image/jpeg",
    "image/png",
    "image/pwg-raster",
];

struct Message<'a> {
    operation: u16,
    header: [u8; 8],
    values: Vec<(&'a str, &'a [u8])>,
    document: &'a [u8],
}

impl<'a> Message<'a> {
    fn parse(input: &'a [u8]) -> Option<Self> {
        let mut header: [u8; 8] = input.get(..8)?.try_into().ok()?;
        let operation = u16::from_be_bytes([header[2], header[3]]);
        if !matches!(header[..2], [1, 0] | [1, 1] | [2, 0]) {
            return None;
        }
        header[2..4].fill(0);
        let mut tail = &input[8..];
        let mut values = Vec::new();
        let mut previous = "";
        loop {
            let tag = take(&mut tail, 1)?[0];
            if tag == 3 {
                return Some(Self {
                    operation,
                    header,
                    values,
                    document: tail,
                });
            }
            if tag <= 0x0f {
                if !matches!(tag, 1 | 2 | 4 | 5 | 6 | 7 | 8 | 9 | 10) {
                    return None;
                }
                previous = "";
                continue;
            }
            if values.len() >= 512 {
                return None;
            }
            let name = sized(&mut tail)?;
            if !name.is_empty() {
                previous = std::str::from_utf8(name).ok()?;
            }
            if previous.is_empty() {
                return None;
            }
            values.push((previous, sized(&mut tail)?));
        }
    }

    fn value(&self, name: &str) -> Option<&'a [u8]> {
        self.values
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| *value)
    }
    fn text(&self, name: &str) -> Option<&'a str> {
        std::str::from_utf8(self.value(name)?).ok()
    }
    fn number(&self, name: &str) -> Option<u32> {
        Some(u32::from_be_bytes(self.value(name)?.try_into().ok()?))
    }
    fn job_id(&self) -> Option<u32> {
        self.number("job-id")
            .or_else(|| self.text("job-uri")?.rsplit('/').next()?.parse().ok())
    }
    fn is_last(&self) -> bool {
        self.value("last-document") == Some(&[1])
    }
}

fn take<'a>(input: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
    let (left, right) = input.split_at_checked(count)?;
    *input = right;
    Some(left)
}
fn sized<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    let count = u16::from_be_bytes(take(input, 2)?.try_into().ok()?);
    take(input, usize::from(count))
}

struct Reply(Vec<u8>);
impl Reply {
    fn new(header: [u8; 8], status: u16) -> Self {
        let mut output = Self(header.to_vec());
        output.0[2..4].copy_from_slice(&status.to_be_bytes());
        output.group(1);
        output.string(0x47, "attributes-charset", "utf-8");
        output.string(0x48, "attributes-natural-language", "zh-cn");
        output
    }
    fn group(&mut self, tag: u8) {
        self.0.push(tag);
    }
    fn attribute(&mut self, tag: u8, name: &str, bytes: &[u8]) {
        self.0.push(tag);
        self.0.extend((name.len() as u16).to_be_bytes());
        self.0.extend(name.as_bytes());
        self.0.extend((bytes.len() as u16).to_be_bytes());
        self.0.extend(bytes);
    }
    fn string(&mut self, tag: u8, name: &str, value: &str) {
        self.attribute(tag, name, value.as_bytes());
    }
    fn integer(&mut self, tag: u8, name: &str, value: u32) {
        self.attribute(tag, name, &value.to_be_bytes());
    }
    fn flag(&mut self, name: &str, value: bool) {
        self.attribute(0x22, name, &[u8::from(value)]);
    }
    fn strings<'a>(&mut self, tag: u8, name: &str, values: impl IntoIterator<Item = &'a str>) {
        for (index, value) in values.into_iter().enumerate() {
            self.string(tag, if index == 0 { name } else { "" }, value);
        }
    }
    fn finish(mut self) -> Response {
        self.0.push(3);
        ([(header::CONTENT_TYPE, "application/ipp")], self.0).into_response()
    }
}

pub(crate) async fn handle(
    State(desk): State<Arc<Desk>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    Path(name): Path<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Response {
    if headers.contains_key(header::ORIGIN) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !headers
        .get(header::CONTENT_TYPE)
        .is_some_and(|value| value == "application/ipp")
    {
        return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response();
    }
    let Some(message) = Message::parse(&bytes) else {
        let mut fallback = [1, 1, 0, 0, 0, 0, 0, 0];
        if let Some(id) = bytes.get(4..8) {
            fallback[4..8].copy_from_slice(id);
        }
        return Reply::new(fallback, BAD).finish();
    };
    if !OPERATIONS.contains(&message.operation) {
        return Reply::new(message.header, 0x0501).finish();
    }
    if known_queue(&desk, address, &name).await.is_err() {
        return Reply::new(message.header, NOT_FOUND).finish();
    }
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("localhost");
    let uri = format!("ipp://{host}/printers/{}", percent(&name));
    let identity = format!("ipp:{}", address.ip());
    let header = message.header;
    let reply = match handle_operation(&desk, &identity, &name, &uri, message).await {
        Ok(reply) => reply,
        Err(code) => Reply::new(header, code),
    };
    reply.finish()
}

async fn handle_operation(
    desk: &Desk,
    owner: &str,
    name: &str,
    uri: &str,
    message: Message<'_>,
) -> Result<Reply, u16> {
    let mut reply = Reply::new(message.header, OK);
    let read_caps = || {
        let name = name.to_owned();
        tokio::task::spawn_blocking(move || printing::capabilities(&name))
    };
    match message.operation {
        11 => {
            let caps = read_caps()
                .await
                .map_err(|_| INTERNAL)?
                .map_err(|_| INTERNAL)?;
            describe_printer(&mut reply, name, uri, &caps);
        }
        2 | 4 | 5 => {
            let _upload = desk.uploads.try_acquire().map_err(|_| BUSY)?;
            let caps = read_caps()
                .await
                .map_err(|_| INTERNAL)?
                .map_err(|_| INTERNAL)?;
            let copies = message.number("copies").unwrap_or(1);
            if !(1..=99).contains(&copies) {
                return Err(UNSUPPORTED);
            }
            let options = options(&message, &caps)?;
            if let Some(format) = message.text("document-format") {
                if !FORMATS.contains(&format) && format != "application/octet-stream" {
                    return Err(WRONG_FORMAT);
                }
            }
            if message.operation == 4 {
                return Ok(reply);
            }
            if message.operation == 5 && !message.document.is_empty() {
                return Err(BAD);
            }
            if message.operation == 2 && !supported_document(message.document) {
                return Err(WRONG_FORMAT);
            }
            let job = Job {
                id: token().map_err(|_| INTERNAL)?,
                owner: owner.to_owned(),
                request_id: token().map_err(|_| INTERNAL)?,
                filename: message
                    .text("job-name")
                    .unwrap_or("IPP 文档")
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(120)
                    .collect(),
                printer: name.to_owned(),
                options,
                copies: copies as u16,
                status: if message.operation == 5 {
                    Status::Receiving
                } else {
                    Status::Queued
                },
                windows_id: None,
                created: now(),
                error: None,
            };
            let saved = desk.store.add(job, message.document).map_err(|_| BUSY)?;
            describe_job(&mut reply, &saved, uri);
        }
        6 | 8 | 9 => {
            let jobs = desk.store.jobs(owner, false);
            let id = message.job_id().ok_or(BAD)?;
            let job = jobs
                .iter()
                .find(|job| job.ipp_id() == id && job.printer == name)
                .ok_or(NOT_FOUND)?;
            match message.operation {
                6 => {
                    let _upload = desk.uploads.try_acquire().map_err(|_| BUSY)?;
                    if !message.document.is_empty() && !supported_document(message.document) {
                        return Err(WRONG_FORMAT);
                    }
                    let saved = desk
                        .store
                        .receive(&job.id, message.document, message.is_last())
                        .map_err(|_| MULTIPLE_DOCUMENTS)?;
                    describe_job(&mut reply, &saved, uri);
                }
                8 => {
                    let mut windows_canceled = false;
                    if matches!(job.status, Status::HandedOff | Status::Uncertain)
                        && let Some(windows_id) = job.windows_id
                    {
                        let printer = job.printer.clone();
                        let title = job.title();
                        tokio::task::spawn_blocking(move || {
                            printing::cancel(&printer, windows_id, &title)
                        })
                        .await
                        .map_err(|_| INTERNAL)?
                        .map_err(|_| UNSUPPORTED)?;
                        windows_canceled = true;
                    }
                    desk.store
                        .change(&job.id, |row| {
                            if !windows_canceled
                                && !matches!(
                                    row.status,
                                    Status::Receiving | Status::Queued | Status::Held
                                )
                            {
                                return Err(std::io::Error::other("作业已经离开等待队列。"));
                            }
                            row.status = Status::Canceled;
                            Ok(())
                        })
                        .map_err(|_| UNSUPPORTED)?;
                }
                _ => describe_job(&mut reply, job, uri),
            }
        }
        10 => {
            let completed = message.text("which-jobs") == Some("completed");
            for job in desk
                .store
                .jobs(owner, false)
                .iter()
                .filter(|job| job.printer == name)
            {
                let terminal = !matches!(
                    job.status,
                    Status::Receiving | Status::Queued | Status::Held | Status::Delivering
                );
                if terminal == completed {
                    describe_job(&mut reply, job, uri);
                }
            }
        }
        _ => return Err(0x0501),
    }
    Ok(reply)
}

fn supported_document(bytes: &[u8]) -> bool {
    bytes.len() <= MAX_FILE
        && [
            b"%PDF-".as_slice(),
            b"\x89PNG\r\n\x1a\n",
            b"\xff\xd8\xff",
            b"RaS2",
        ]
        .iter()
        .any(|sig| bytes.starts_with(sig))
}

fn media_name(paper: &Paper) -> String {
    let w = paper.width;
    let h = paper.height;
    for (width, height, name) in [
        (210.0, 297.0, "iso_a4_210x297mm"),
        (148.0, 210.0, "iso_a5_148x210mm"),
        (215.9, 279.4, "na_letter_8.5x11in"),
        (215.9, 355.6, "na_legal_8.5x14in"),
        (297.0, 420.0, "iso_a3_297x420mm"),
        (105.0, 148.0, "iso_a6_105x148mm"),
    ] {
        if (w - width).abs() < 0.6 && (h - height).abs() < 0.6 {
            return name.into();
        }
    }
    format!("custom_label_{w}x{h}mm")
}

fn options(message: &Message<'_>, caps: &Capabilities) -> Result<Options, u16> {
    let mut settings = Options::default();
    if let Some(name) = message.text("media") {
        if name != "auto" {
            settings.paper = Some(
                caps.papers
                    .iter()
                    .find(|paper| media_name(paper) == name)
                    .ok_or(UNSUPPORTED)?
                    .id,
            );
        }
    }
    settings.landscape = match message.number("orientation-requested") {
        Some(3) => Some(false),
        Some(4) => Some(true),
        None | Some(7) => None,
        _ => return Err(UNSUPPORTED),
    };
    settings.duplex = match message.text("sides") {
        Some("two-sided-long-edge") if caps.duplex => Some(true),
        Some("one-sided") => Some(false),
        None => None,
        _ => return Err(UNSUPPORTED),
    };
    settings.color = match message.text("print-color-mode") {
        Some("color") if caps.color => Some(true),
        Some("monochrome") => Some(false),
        None | Some("auto") => None,
        _ => return Err(UNSUPPORTED),
    };
    settings.scaling = match message.text("print-scaling") {
        Some("none") => Scaling::Actual,
        Some("fill") => Scaling::Fill,
        None if message.document.starts_with(b"RaS2") => Scaling::Actual,
        _ => Scaling::Fit,
    };
    Ok(settings)
}

fn describe_printer(out: &mut Reply, name: &str, uri: &str, caps: &Capabilities) {
    out.group(4);
    out.string(0x45, "printer-uri-supported", uri);
    out.string(0x44, "uri-authentication-supported", "none");
    out.string(0x44, "uri-security-supported", "none");
    out.string(0x42, "printer-name", name);
    out.string(0x41, "printer-info", name);
    out.string(0x41, "printer-make-and-model", "Print Hub Windows Driver");
    out.integer(0x23, "printer-state", if caps.offline { 5 } else { 3 });
    out.string(
        0x44,
        "printer-state-reasons",
        if caps.offline { "offline" } else { "none" },
    );
    out.flag("printer-is-accepting-jobs", true);
    out.integer(0x21, "queued-job-count", 0);
    out.integer(0x21, "printer-up-time", 1);
    out.strings(0x44, "ipp-versions-supported", ["1.1", "2.0"]);
    for (index, op) in OPERATIONS.iter().enumerate() {
        out.integer(
            0x23,
            if index == 0 {
                "operations-supported"
            } else {
                ""
            },
            u32::from(*op),
        );
    }
    out.string(0x47, "charset-configured", "utf-8");
    out.string(0x47, "charset-supported", "utf-8");
    out.string(0x48, "natural-language-configured", "zh-cn");
    out.strings(
        0x48,
        "generated-natural-language-supported",
        ["zh-cn", "en"],
    );
    out.string(0x49, "document-format-default", "application/pdf");
    out.strings(0x49, "document-format-supported", FORMATS);
    out.flag("multiple-document-jobs-supported", false);
    out.flag("color-supported", caps.color);
    out.string(
        0x44,
        "print-color-mode-default",
        if caps.color { "color" } else { "monochrome" },
    );
    out.strings(
        0x44,
        "print-color-mode-supported",
        if caps.color {
            &["monochrome", "color"][..]
        } else {
            &["monochrome"][..]
        }
        .iter()
        .copied(),
    );
    out.string(0x44, "sides-default", "one-sided");
    out.strings(
        0x44,
        "sides-supported",
        if caps.duplex {
            &["one-sided", "two-sided-long-edge"][..]
        } else {
            &["one-sided"][..]
        }
        .iter()
        .copied(),
    );
    out.integer(0x21, "copies-default", 1);
    out.attribute(0x33, "copies-supported", &[0, 0, 0, 1, 0, 0, 0, 99]);
    out.integer(
        0x23,
        "orientation-requested-default",
        if caps.landscape { 4 } else { 3 },
    );
    out.integer(0x23, "orientation-requested-supported", 3);
    out.integer(0x23, "", 4);
    out.string(0x44, "print-scaling-default", "fit");
    out.strings(0x44, "print-scaling-supported", ["fit", "fill", "none"]);
    let resolution = [0, 0, 1, 44, 0, 0, 1, 44, 3];
    for attr in [
        "printer-resolution-default",
        "printer-resolution-supported",
        "pwg-raster-document-resolution-supported",
    ] {
        out.attribute(0x32, attr, &resolution);
    }
    out.strings(
        0x44,
        "pwg-raster-document-type-supported",
        ["sgray_8", "srgb_8"],
    );
    out.string(0x44, "pwg-raster-document-sheet-back", "normal");
    if let Some(default) = caps
        .papers
        .iter()
        .find(|paper| paper.id == caps.default_paper)
        .or_else(|| caps.papers.first())
    {
        out.string(0x44, "media-default", &media_name(default));
        let media: std::collections::BTreeSet<_> = caps.papers.iter().map(media_name).collect();
        out.strings(0x44, "media-supported", media.iter().map(String::as_str));
    }
}

fn describe_job(out: &mut Reply, job: &Job, uri: &str) {
    let state = match job.status {
        Status::Receiving | Status::Held => 4,
        Status::Queued => 3,
        Status::Delivering => 5,
        Status::Canceled => 7,
        Status::Failed | Status::Uncertain => 8,
        Status::HandedOff => 9,
    };
    out.group(2);
    out.integer(0x21, "job-id", job.ipp_id());
    out.string(0x45, "job-uri", &format!("{uri}/{}", job.ipp_id()));
    out.string(0x45, "job-printer-uri", uri);
    out.string(0x42, "job-name", &job.filename);
    out.integer(0x23, "job-state", state);
    out.string(
        0x44,
        "job-state-reasons",
        match job.status {
            Status::Receiving => "job-data-insufficient",
            Status::HandedOff => "job-completed-with-warnings",
            Status::Failed | Status::Uncertain => "aborted-by-system",
            Status::Canceled => "job-canceled-by-user",
            _ => "none",
        },
    );
}

fn percent(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_packet_without_mistaking_document_bytes_for_attributes() {
        let mut data = Reply::new([2, 0, 0, 2, 0, 0, 0, 6], 2);
        data.string(0x42, "job-name", "办公室");
        data.0.push(3);
        data.0.extend(b"%PDF-sample");
        let request = Message::parse(&data.0).unwrap();
        assert_eq!(request.operation, 2);
        assert_eq!(request.text("job-name"), Some("办公室"));
        assert_eq!(request.document, b"%PDF-sample");
        assert!(Message::parse(&data.0[..10]).is_none());
    }
}
