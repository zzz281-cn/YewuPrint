use crate::document::{Document, Page};
use print_core::Area;
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Write},
    ptr,
};
use windows_sys::Win32::{
    Foundation::POINT,
    Graphics::{Gdi::*, Printing::*},
    Storage::Xps::*,
};

#[derive(Clone, Serialize)]
pub struct Queue {
    pub name: String,
    pub default: bool,
}

#[derive(Clone, Serialize)]
pub struct Paper {
    pub id: u16,
    pub name: String,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Serialize)]
pub struct Capabilities {
    pub papers: Vec<Paper>,
    pub default_paper: u16,
    pub width: f64,
    pub height: f64,
    pub landscape: bool,
    pub duplex: bool,
    pub color: bool,
    pub port: String,
    pub offline: bool,
    pub manual_gap: bool,
    pub queued: u32,
    pub reason: Option<String>,
    pub supplies: Option<&'static str>,
}

pub use print_core::{Scale as Scaling, options::Options};

struct Printer {
    handle: PRINTER_HANDLE,
    name: Vec<u16>,
}

pub(crate) struct QueueLink {
    driver: String,
    queued: u32,
    pub port: String,
    pub status: u32,
    pub work_offline: bool,
}

impl QueueLink {
    pub fn is_q5(&self) -> bool {
        self.driver.eq_ignore_ascii_case(crate::q5_usb::QUEUE)
            && crate::q5_usb::is_usb_port(&self.port)
    }
    fn reason(&self) -> Option<String> {
        if self.work_offline {
            return Some("脱机使用".into());
        }
        for (flag, msg) in [
            (PRINTER_STATUS_PAPER_JAM, "卡纸"),
            (PRINTER_STATUS_PAPER_OUT, "缺纸"),
            (PRINTER_STATUS_PAUSED, "队列暂停"),
            (
                PRINTER_STATUS_OFFLINE | PRINTER_STATUS_SERVER_OFFLINE,
                "设备离线",
            ),
            (PRINTER_STATUS_NO_TONER, "耗材用尽"),
            (PRINTER_STATUS_DOOR_OPEN, "机盖打开"),
            (PRINTER_STATUS_ERROR, "驱动报告错误"),
        ] {
            if self.status & flag != 0 {
                return Some(msg.into());
            }
        }
        None
    }
}

pub(crate) fn queue_link(name: &str) -> io::Result<QueueLink> {
    Printer::open(name)?.link()
}

pub(crate) fn installed_drivers() -> io::Result<Vec<String>> {
    let (mut bytes, mut count) = (0, 0);
    unsafe {
        EnumPrinterDriversW(
            ptr::null(),
            ptr::null(),
            2,
            ptr::null_mut(),
            0,
            &mut bytes,
            &mut count,
        )
    };
    if bytes == 0 {
        return Ok(Vec::new());
    }
    let mut storage = buffer(bytes)?;
    let ok = unsafe {
        EnumPrinterDriversW(
            ptr::null(),
            ptr::null(),
            2,
            storage.as_mut_ptr().cast(),
            bytes,
            &mut bytes,
            &mut count,
        )
    };
    if ok == 0 || count as usize > size_of_val(storage.as_slice()) / size_of::<DRIVER_INFO_2W>() {
        return Err(win_error("无法读取已安装的打印驱动"));
    }
    let drivers = unsafe {
        std::slice::from_raw_parts(storage.as_ptr().cast::<DRIVER_INFO_2W>(), count as usize)
    };
    drivers
        .iter()
        .map(|driver| read_wide(&storage, driver.pName))
        .collect()
}

impl Printer {
    fn open(name: &str) -> io::Result<Self> {
        let name = wide(name);
        let mut handle = PRINTER_HANDLE::default();
        if unsafe { OpenPrinterW(name.as_ptr(), &mut handle, ptr::null()) } == 0 {
            return Err(win_error("无法打开打印队列"));
        }
        Ok(Self { handle, name })
    }

    fn link(&self) -> io::Result<QueueLink> {
        let mut needed = 0;
        unsafe { GetPrinterW(self.handle, 2, ptr::null_mut(), 0, &mut needed) };
        let mut buffer = buffer(needed)?;
        if unsafe {
            GetPrinterW(
                self.handle,
                2,
                buffer.as_mut_ptr().cast(),
                needed,
                &mut needed,
            )
        } == 0
            || (needed as usize) < size_of::<PRINTER_INFO_2W>()
        {
            return Err(win_error("无法读取队列状态"));
        }
        let info = unsafe { &*buffer.as_ptr().cast::<PRINTER_INFO_2W>() };
        Ok(QueueLink {
            driver: read_wide(&buffer, info.pDriverName)?,
            queued: info.cJobs,
            port: read_wide(&buffer, info.pPortName)?,
            status: info.Status,
            work_offline: info.Attributes & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0,
        })
    }

    fn devmode(&self, options: &Options, copies: u16) -> io::Result<(Vec<usize>, u16)> {
        let len = unsafe {
            DocumentPropertiesW(
                ptr::null_mut(),
                self.handle,
                self.name.as_ptr(),
                ptr::null_mut(),
                ptr::null(),
                0,
            )
        };
        let mut input = buffer(u32::try_from(len).unwrap_or(0))?;
        let input_ptr = input.as_mut_ptr().cast::<DEVMODEW>();
        if (len as usize) < size_of::<DEVMODEW>()
            || unsafe {
                DocumentPropertiesW(
                    ptr::null_mut(),
                    self.handle,
                    self.name.as_ptr(),
                    input_ptr,
                    ptr::null(),
                    DM_OUT_BUFFER,
                )
            } != 1
        {
            return Err(win_error("无法读取驱动默认设置"));
        }
        let dev = unsafe { &mut *input_ptr };
        let print = unsafe { &mut dev.Anonymous1.Anonymous1 };
        let mut repeat = copies;
        if dev.dmFields & DM_COPIES != 0 {
            print.dmCopies = copies as i16;
            repeat = 1;
        }
        if dev.dmFields & DM_SCALE != 0 {
            print.dmScale = 100;
        }
        if let Some(landscape) = options.landscape {
            dev.dmFields |= DM_ORIENTATION;
            print.dmOrientation = if landscape {
                DMORIENT_LANDSCAPE
            } else {
                DMORIENT_PORTRAIT
            } as i16;
        }
        if let (Some(width), Some(height)) = (options.width, options.height) {
            dev.dmFields &= !(DM_PAPERSIZE | DM_FORMNAME);
            dev.dmFields |= DM_PAPERWIDTH | DM_PAPERLENGTH;
            print.dmPaperSize = 0;
            print.dmPaperWidth = (width * 10.0).round() as i16;
            print.dmPaperLength = (height * 10.0).round() as i16;
        } else if let Some(paper) = options.paper {
            dev.dmFields &= !(DM_PAPERWIDTH | DM_PAPERLENGTH | DM_FORMNAME);
            dev.dmFields |= DM_PAPERSIZE;
            print.dmPaperSize = paper as i16;
        }
        if let Some(color) = options.color {
            dev.dmFields |= DM_COLOR;
            dev.dmColor = if color {
                DMCOLOR_COLOR
            } else {
                DMCOLOR_MONOCHROME
            } as i16;
        }
        if let Some(duplex) = options.duplex {
            dev.dmFields |= DM_DUPLEX;
            dev.dmDuplex = if duplex {
                DMDUP_VERTICAL
            } else {
                DMDUP_SIMPLEX
            } as i16;
        }
        let mut output = buffer(len as u32)?;
        if unsafe {
            DocumentPropertiesW(
                ptr::null_mut(),
                self.handle,
                self.name.as_ptr(),
                output.as_mut_ptr().cast(),
                input_ptr,
                DM_IN_BUFFER | DM_OUT_BUFFER,
            )
        } != 1
        {
            return Err(io::Error::other("打印驱动未接受该纸张或打印设置。"));
        }
        let result = unsafe { &*output.as_ptr().cast::<DEVMODEW>() };
        let settings = unsafe { result.Anonymous1.Anonymous1 };
        if options
            .paper
            .is_some_and(|id| settings.dmPaperSize as u16 != id)
            || options
                .landscape
                .is_some_and(|flag| settings.dmOrientation != if flag { 2 } else { 1 })
            || options.duplex == Some(true) && result.dmDuplex != DMDUP_VERTICAL as i16
        {
            return Err(io::Error::other("打印驱动未应用所选纸张、方向或双面设置。"));
        }
        if repeat == 1 && settings.dmCopies != copies as i16 && copies > 1 {
            return Err(io::Error::other("打印驱动未应用所选份数。"));
        }
        Ok((output, repeat))
    }
}

impl Drop for Printer {
    fn drop(&mut self) {
        unsafe { ClosePrinter(self.handle) };
    }
}

pub fn list() -> io::Result<Vec<Queue>> {
    let mut needed = 0;
    let mut count = 0;
    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let result = unsafe {
        EnumPrintersW(
            flags,
            ptr::null(),
            4,
            ptr::null_mut(),
            0,
            &mut needed,
            &mut count,
        )
    };
    if result != 0 && needed == 0 {
        return Ok(Vec::new());
    }
    let mut storage = buffer(needed)?;
    if unsafe {
        EnumPrintersW(
            flags,
            ptr::null(),
            4,
            storage.as_mut_ptr().cast(),
            needed,
            &mut needed,
            &mut count,
        )
    } == 0
        || count as usize > size_of_val(storage.as_slice()) / size_of::<PRINTER_INFO_4W>()
    {
        return Err(win_error("读取 Windows 打印机列表失败"));
    }
    let mut default_len = 0;
    unsafe { GetDefaultPrinterW(ptr::null_mut(), &mut default_len) };
    let mut default_name = vec![0u16; default_len as usize];
    let default = if default_len != 0
        && unsafe { GetDefaultPrinterW(default_name.as_mut_ptr(), &mut default_len) } != 0
    {
        utf16(&default_name)
    } else {
        String::new()
    };
    let entries = unsafe {
        std::slice::from_raw_parts(storage.as_ptr().cast::<PRINTER_INFO_4W>(), count as usize)
    };
    let mut queues = Vec::new();
    for entry in entries {
        let name = read_wide(&storage, entry.pPrinterName)?;
        let lower = name.to_lowercase();
        if name.is_empty()
            || lower == "fax"
            || ["xps document writer", "onenote", "pdf"]
                .iter()
                .any(|part| lower.contains(part))
        {
            continue;
        }
        queues.push(Queue {
            default: name.eq_ignore_ascii_case(&default),
            name,
        });
    }
    queues.sort_by(|left, right| {
        right
            .default
            .cmp(&left.default)
            .then_with(|| left.name.cmp(&right.name))
    });
    queues.dedup_by(|left, right| left.name == right.name);
    Ok(queues)
}

// USBPRINT instance IDs end in an exact Windows port name. Never infer
// presence from another port with the same driver or from the queue alone.
fn port_problem(port: &str, known: &[String], present: &[String]) -> Option<&'static str> {
    let matches = |id: &&String| {
        id.rsplit_once('&')
            .is_some_and(|(_, suffix)| suffix.eq_ignore_ascii_case(port))
    };
    let mut active = present.iter().filter(matches);
    match active.next() {
        Some(id)
            if active.next().is_none()
                && known
                    .iter()
                    .filter(matches)
                    .all(|old| old.eq_ignore_ascii_case(id)) =>
        {
            None
        }
        None if known.iter().any(|id| matches(&id)) => Some("USB 未连接"),
        _ => Some("USB 连接待确认"),
    }
}
fn usb_problem(name: &str, port: &str, q5: bool) -> Option<&'static str> {
    use crate::q5_usb;
    if !q5_usb::is_usb_port(port) {
        return None;
    }
    if q5 {
        return match q5_usb::Printer::named(name).and_then(|p| p.binding()) {
            Ok(b) if !b.present => Some("USB 未连接"),
            Ok(b) if !b.can_submit() => Some("USB 队列不可用"),
            Ok(_) => None,
            Err(_) => Some("USB 连接待确认"),
        };
    }
    match (
        q5_usb::usb_printer_ids(false),
        q5_usb::usb_printer_ids(true),
    ) {
        (Ok(known), Ok(present)) => port_problem(port, &known, &present),
        _ => Some("USB 连接待确认"),
    }
}

pub fn check_usb(name: &str) -> io::Result<()> {
    let link = queue_link(name)?;
    if let Some(reason) = usb_problem(name, &link.port, link.is_q5()) {
        return Err(io::Error::other(reason));
    }
    Ok(())
}

impl Capabilities {
    pub fn with_presence(mut self, name: &str) -> Self {
        if let Some(problem) = usb_problem(name, &self.port, self.manual_gap) {
            self.reason = Some(problem.into());
            self.offline = true;
        }
        self
    }
}

pub fn capabilities(name: &str) -> io::Result<Capabilities> {
    Ok(driver_caps(name)?.with_presence(name))
}

pub fn driver_caps(name: &str) -> io::Result<Capabilities> {
    let printer = Printer::open(name)?;
    let link = printer.link()?;
    let manual_gap = link.is_q5();
    let reason = link.reason();
    let offline = reason.is_some();
    let port = link.port;
    let port_wide = wide(&port);
    let (mode, _) = printer.devmode(&Options::default(), 1)?;
    let info = unsafe { &*mode.as_ptr().cast::<DEVMODEW>() };
    let settings = unsafe { info.Anonymous1.Anonymous1 };
    let cap = |kind, output| unsafe {
        DeviceCapabilitiesW(
            printer.name.as_ptr(),
            port_wide.as_ptr(),
            kind,
            output,
            info,
        )
    };
    let paper_count = cap(DC_PAPERS, ptr::null_mut());
    let mut papers = Vec::new();
    if (1..=1024).contains(&paper_count) {
        let mut ids = vec![0u16; 4096];
        let mut sizes = vec![POINT::default(); 4096];
        let mut names = vec![[0u16; 64]; 4096];
        if cap(DC_PAPERS, ids.as_mut_ptr()) == paper_count
            && cap(DC_PAPERSIZE, sizes.as_mut_ptr().cast()) == paper_count
            && cap(DC_PAPERNAMES, names.as_mut_ptr().cast()) == paper_count
        {
            for idx in 0..paper_count as usize {
                let size = sizes[idx];
                if size.x > 0 && size.y > 0 {
                    papers.push(Paper {
                        id: ids[idx],
                        name: utf16(&names[idx]),
                        width: f64::from(size.x) / 10.0,
                        height: f64::from(size.y) / 10.0,
                    });
                }
            }
        }
    }
    let dc = Device::open(&printer.name, &mode)?;
    let (width, height) = dc.physical_mm();
    Ok(Capabilities {
        papers,
        default_paper: settings.dmPaperSize as u16,
        width,
        height,
        landscape: settings.dmOrientation == DMORIENT_LANDSCAPE as i16,
        duplex: cap(DC_DUPLEX, ptr::null_mut()) == 1,
        color: cap(DC_COLORDEVICE, ptr::null_mut()) == 1,
        port,
        offline,
        manual_gap,
        queued: link.queued,
        supplies: if link.status & PRINTER_STATUS_NO_TONER != 0 {
            Some("耗材用尽")
        } else if link.status & PRINTER_STATUS_TONER_LOW != 0 {
            Some("耗材余量低")
        } else {
            None
        },
        reason,
    })
}

#[derive(Clone, Serialize)]
pub struct Layout {
    width: f64,
    height: f64,
    left: f64,
    top: f64,
    printable_width: f64,
    printable_height: f64,
}

// Query the same driver mode as delivery without starting a print job.
pub fn layout(name: &str, options: &Options) -> io::Result<Layout> {
    options.validate(name)?;
    let printer = Printer::open(name)?;
    let (mode, _) = printer.devmode(options, 1)?;
    let dc = Device::open(&printer.name, &mode)?;
    let (width, height) = dc.physical_mm();
    let dx = 25.4 / f64::from(dc.cap(LOGPIXELSX).max(1));
    let dy = 25.4 / f64::from(dc.cap(LOGPIXELSY).max(1));
    if width <= 0.0 || height <= 0.0 || dc.cap(HORZRES) <= 0 || dc.cap(VERTRES) <= 0 {
        return Err(io::Error::other("驱动未返回有效的可打印区域。"));
    }
    Ok(Layout {
        width,
        height,
        left: f64::from(dc.cap(PHYSICALOFFSETX)) * dx,
        top: f64::from(dc.cap(PHYSICALOFFSETY)) * dy,
        printable_width: f64::from(dc.cap(HORZRES)) * dx,
        printable_height: f64::from(dc.cap(VERTRES)) * dy,
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Usage {
    pub pages: u32,
    pub sheets: u32,
    pub sides: u32,
    pub duplex: bool,
    pub width: f64,
    pub height: f64,
    pub label: bool,
}

fn usage(
    pages: usize,
    options: &Options,
    copies: u16,
    duplex: bool,
    size: (f64, f64),
    label: bool,
) -> Usage {
    let [pages, sides, sheets] = print_core::counts(pages as u32, options.nup, copies, duplex);
    Usage {
        pages,
        sides,
        sheets,
        duplex,
        width: size.0,
        height: size.1,
        label,
    }
}

pub fn deliver(
    name: &str,
    title: &str,
    options: &Options,
    copies: u16,
    file: &Document,
    started: impl FnOnce(u32) -> io::Result<()>,
) -> io::Result<(u32, Usage)> {
    options.validate(name)?;
    check_usb(name)?;
    if let (Some(width), Some(height)) = (options.width, options.height) {
        if queue_link(name)?.is_q5() {
            let stats = usage(
                options.output_indices(file.pages()?)?.len(),
                options,
                copies,
                false,
                (width, height),
                true,
            );
            return q5_label(name, title, options, copies, file, width, height, started)
                .map(|id| (id, stats));
        }
        if options.gap.is_some() {
            return Err(io::Error::other("所选设备不支持 Q5 标签指令。"));
        }
    }
    let printer = Printer::open(name)?;
    // Explicit ordering is handled here. Never multiply the copies again in the driver.
    let (mode, driver_repeat) =
        printer.devmode(options, if options.collate.is_some() { 1 } else { copies })?;
    let repeat = if options.collate.is_some() {
        copies
    } else {
        driver_repeat
    };
    let dc = Device::open(&printer.name, &mode)?;
    if let (Some(width), Some(height)) = (options.width, options.height) {
        let (reported_width, reported_height) = dc.physical_mm();
        let (width, height) = if options.landscape == Some(true) {
            (height, width)
        } else {
            (width, height)
        };
        if (reported_width - width).abs() > 2.0 || (reported_height - height).abs() > 2.0 {
            return Err(io::Error::other(
                "驱动未应用自定义纸张，请先在 Windows 驱动中添加纸型。",
            ));
        }
    }
    let pages = options.output_indices(file.pages()?)?;
    let per_side = usize::from(options.nup.max(1));
    let page_count = pages.len().div_ceil(per_side);
    let dev = unsafe { &*mode.as_ptr().cast::<DEVMODEW>() };
    let duplex = dev.dmFields & DM_DUPLEX != 0 && matches!(dev.dmDuplex, 2 | 3);
    let stats = usage(
        pages.len(),
        options,
        copies,
        duplex,
        dc.physical_mm(),
        false,
    );
    let title = wide(title);
    let info = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: title.as_ptr(),
        ..Default::default()
    };
    let id = unsafe { StartDocW(dc.0, &info) };
    if id <= 0 {
        return Err(win_error("无法创建 Windows 打印作业"));
    }
    let result = (|| {
        started(id as u32)?;
        let order = side_order(page_count, repeat, duplex, options.collate.unwrap_or(true));
        for side_index in order {
            let start = side_index * per_side;
            let side = pages.get(start..).unwrap_or_default();
            let side = &side[..side.len().min(per_side)];
            if unsafe { StartPage(dc.0) } <= 0 {
                return Err(win_error("无法开始打印页面"));
            }
            for (slot, &index) in side.iter().enumerate() {
                dc.paint(file.page(index)?, &options.for_page(index), slot)?;
            }
            if unsafe { EndPage(dc.0) } <= 0 {
                return Err(win_error("页面交付失败"));
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        unsafe { AbortDoc(dc.0) };
        return Err(error);
    }
    if unsafe { EndDoc(dc.0) } <= 0 {
        return Err(win_error("Windows 打印作业交付失败"));
    }
    Ok((id as u32, stats))
}

// Repeat physical sheets, keeping both faces together. A sentinel side
// pads an odd duplex document before the next copy starts.
fn side_order(sides: usize, copies: u16, duplex: bool, collate: bool) -> Vec<usize> {
    let faces = if duplex { 2 } else { 1 };
    let sheets = sides.div_ceil(faces);
    let copies = usize::from(copies);
    let mut result = Vec::new();
    for i in 0..sheets * copies {
        let sheet = if collate { i % sheets } else { i / copies };
        for face in 0..faces {
            let side = sheet * faces + face;
            if side < sides || i + 1 < sheets * copies {
                result.push(side);
            }
        }
    }
    result
}

#[test]
fn page_copy_order() {
    assert_eq!(
        side_order(2, 5, false, false),
        [0, 0, 0, 0, 0, 1, 1, 1, 1, 1]
    );
    assert_eq!(side_order(2, 3, false, true), [0, 1, 0, 1, 0, 1]);
    assert_eq!(side_order(3, 2, true, true), [0, 1, 2, 3, 0, 1, 2]);
    assert_eq!(side_order(3, 2, true, false), [0, 1, 0, 1, 2, 3, 2]);
}

fn q5_label(
    name: &str,
    title: &str,
    options: &Options,
    copies: u16,
    file: &Document,
    width: f64,
    height: f64,
    started: impl FnOnce(u32) -> io::Result<()>,
) -> io::Result<u32> {
    options.validate_q5(width, height)?;
    let printer = crate::q5_usb::Printer::named(name)?;
    // The USB binding identifies the original Q5 queue. Windows still owns spooling and USB delivery.
    let binding = printer.binding()?;
    if !binding.can_submit() {
        return Err(io::Error::other("请连接 Q5 并检查纸张，然后重新提交。"));
    }
    let mut raw = q5_setup(width, height, options.gap)?;
    let pages = options.indices(file.pages()?)?;
    let collate = options.collate == Some(true) && pages.len() > 1;
    for index in pages {
        write_q5_page(
            &mut raw,
            file.page(index)?,
            &options.for_page(index),
            if !options.page_copies.is_empty() {
                options.repetitions(index)
            } else if collate {
                1
            } else {
                copies
            },
            width,
            height,
        )?;
    }
    printer.submit_repeated(title, &raw, if collate { copies } else { 1 }, started)
}

fn q5_setup(width: f64, height: f64, gap: Option<f64>) -> io::Result<Vec<u8>> {
    let mut raw = Vec::new();
    write!(raw, "SIZE {width:.1} mm,{height:.1} mm\r\n")?;
    if let Some(gap) = gap {
        if gap == 0.0 {
            raw.extend_from_slice(b"GAP 0,0\r\n");
        } else {
            write!(raw, "GAP {gap:.2} mm,0 mm\r\n")?;
        }
    }
    raw.extend_from_slice(b"DIRECTION 1\r\nREFERENCE 0,0\r\n");
    Ok(raw)
}

fn write_q5_page(
    raw: &mut Vec<u8>,
    page: Page,
    options: &Options,
    copies: u16,
    width: f64,
    height: f64,
) -> io::Result<()> {
    let (bitmap, width_mm, height_mm) = prepared(page, options, width, height);
    let (dots_x, dots_y) = ((width * 8.0).round() as u32, (height * 8.0).round() as u32);
    let p = place(
        Area::full([f64::from(dots_x) / 8., f64::from(dots_y) / 8.]),
        width_mm,
        height_mm,
        options,
    )?;
    let (image_x, image_y) = (width_mm * 8. * p.scale, height_mm * 8. * p.scale);
    let (left, top) = (
        p.center[0] * 8. - image_x / 2.,
        p.center[1] * 8. - image_y / 2.,
    );
    let row = dots_x.div_ceil(8) as usize;
    write!(raw, "CLS\r\nBITMAP 0,0,{row},{dots_y},0,")?;
    let raster = print_core::label::dots(
        bitmap.as_raw(),
        [bitmap.width() as usize, bitmap.height() as usize],
        [dots_x as usize, dots_y as usize],
        [left, top, image_x, image_y],
    );
    if raster.len() != row * dots_y as usize {
        return Err(io::Error::other("标签点阵尺寸无效。"));
    }
    raw.extend_from_slice(&raster);
    write!(raw, "\r\nPRINT 1,{copies}\r\n")?;
    Ok(())
}

fn prepared(mut page: Page, options: &Options, w: f64, h: f64) -> (image::RgbaImage, f64, f64) {
    if let Some([left, top, width, height]) = options.crop {
        let (x, w) = print_core::crop(left, width, page.pixels.width());
        let (y, h) = print_core::crop(top, height, page.pixels.height());
        page.width_mm *= width;
        page.height_mm *= height;
        page.pixels = image::imageops::crop_imm(&page.pixels, x, y, w, h).to_image();
    }
    if options.trim {
        let (width, height) = page.pixels.dimensions();
        if let Some([x0, y0, cw, ch]) = print_core::image::trim(page.pixels.as_raw(), width, height)
        {
            page.width_mm *= f64::from(cw) / f64::from(width);
            page.height_mm *= f64::from(ch) / f64::from(height);
            page.pixels = image::imageops::crop_imm(&page.pixels, x0, y0, cw, ch).to_image();
        }
    }
    let angle = print_core::angle(
        options.rotation,
        options.auto_rotate,
        [w, h],
        [page.width_mm, page.height_mm],
    );
    rotated(page, angle)
}

fn rotated(page: Page, rotation: u16) -> (image::RgbaImage, f64, f64) {
    let (width, height) = if matches!(rotation, 90 | 270) {
        (page.height_mm, page.width_mm)
    } else {
        (page.width_mm, page.height_mm)
    };
    let bitmap = match rotation {
        90 => image::imageops::rotate90(&page.pixels),
        180 => image::imageops::rotate180(&page.pixels),
        270 => image::imageops::rotate270(&page.pixels),
        _ => page.pixels,
    };
    (bitmap, width, height)
}

fn place(area: Area, w: f64, h: f64, options: &Options) -> io::Result<print_core::Placement> {
    area.place(
        [w, h],
        options.scaling,
        [options.offset_x, options.offset_y],
    )
    .ok_or_else(|| io::Error::other("设备未返回有效的可打印区域。"))
}

pub fn cancel(name: &str, id: u32, title: &str) -> io::Result<()> {
    let printer = Printer::open(name)?;
    let mut needed = 0;
    unsafe { GetJobW(printer.handle, id, 1, ptr::null_mut(), 0, &mut needed) };
    let mut storage =
        buffer(needed).map_err(|_| io::Error::other("该作业已离开 Windows 队列。"))?;
    if unsafe {
        GetJobW(
            printer.handle,
            id,
            1,
            storage.as_mut_ptr().cast(),
            needed,
            &mut needed,
        )
    } == 0
        || (needed as usize) < size_of::<JOB_INFO_1W>()
    {
        return Err(io::Error::other("该作业已离开 Windows 队列。"));
    }
    let job = unsafe { &*storage.as_ptr().cast::<JOB_INFO_1W>() };
    if read_wide(&storage, job.pDocument)? != title {
        return Err(io::Error::other("Windows 作业编号已复用。"));
    }
    if unsafe { SetJobW(printer.handle, id, 0, ptr::null(), JOB_CONTROL_CANCEL) } == 0 {
        return Err(win_error("Windows 未接受取消请求"));
    }
    Ok(())
}

struct Device(HDC);
impl Device {
    fn open(name: &[u16], mode: &[usize]) -> io::Result<Self> {
        let driver = wide("WINSPOOL");
        let handle = unsafe {
            CreateDCW(
                driver.as_ptr(),
                name.as_ptr(),
                ptr::null(),
                mode.as_ptr().cast(),
            )
        };
        if handle.is_null() {
            return Err(win_error("无法连接 Windows 打印驱动"));
        }
        Ok(Self(handle))
    }

    fn cap(&self, index: u32) -> i32 {
        unsafe { GetDeviceCaps(self.0, index as i32) }
    }

    fn physical_mm(&self) -> (f64, f64) {
        let mm = |size, dpi| f64::from(self.cap(size)) * 25.4 / f64::from(self.cap(dpi).max(1));
        (
            mm(PHYSICALWIDTH, LOGPIXELSX),
            mm(PHYSICALHEIGHT, LOGPIXELSY),
        )
    }

    fn paint(&self, page: Page, options: &Options, slot: usize) -> io::Result<()> {
        let dpi_x = f64::from(self.cap(LOGPIXELSX).max(1));
        let dpi_y = f64::from(self.cap(LOGPIXELSY).max(1));
        let (sw, sh) = self.physical_mm();
        let origin = [
            f64::from(self.cap(PHYSICALOFFSETX)) * 25.4 / dpi_x,
            f64::from(self.cap(PHYSICALOFFSETY)) * 25.4 / dpi_y,
        ];
        let size = [
            f64::from(self.cap(HORZRES)) * 25.4 / dpi_x,
            f64::from(self.cap(VERTRES)) * 25.4 / dpi_y,
        ];
        let area = Area {
            sheet: [sw, sh],
            origin,
            size,
        }
        .cell(options.nup, slot);
        let (bitmap, w, h) = prepared(page, options, area.size[0], area.size[1]);
        let p = place(area, w, h, options)?;
        let width = (w * p.scale * dpi_x / 25.4).round().max(1.);
        let height = (h * p.scale * dpi_y / 25.4).round().max(1.);
        let center_x = (p.center[0] - origin[0]) * dpi_x / 25.4;
        let center_y = (p.center[1] - origin[1]) * dpi_y / 25.4;
        let (bw, bh) = (bitmap.width() as i32, bitmap.height() as i32);
        let mut bytes = bitmap.into_raw();
        for pixel in bytes.chunks_exact_mut(4) {
            let alpha = u16::from(pixel[3]);
            for value in &mut pixel[..3] {
                *value = ((u16::from(*value) * alpha + 255 * (255 - alpha)) / 255) as u8;
            }
            pixel.swap(0, 2);
            pixel[3] = 0;
        }
        let bitmap_info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: bw,
                biHeight: -bh,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            SetStretchBltMode(self.0, HALFTONE);
        }
        let result = unsafe {
            StretchDIBits(
                self.0,
                (center_x - width / 2.0).round() as i32,
                (center_y - height / 2.0).round() as i32,
                width as i32,
                height as i32,
                0,
                0,
                bw,
                bh,
                bytes.as_ptr().cast(),
                &bitmap_info,
                DIB_RGB_COLORS,
                SRCCOPY,
            )
        };
        if result == 0 || result == -1 {
            return Err(win_error("打印驱动未能绘制页面"));
        }
        Ok(())
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe { DeleteDC(self.0) };
    }
}

fn buffer(bytes: u32) -> io::Result<Vec<usize>> {
    if bytes == 0 || bytes > 16 * 1024 * 1024 {
        return Err(io::Error::other("Windows 打印队列返回的数据无效。"));
    }
    Ok(vec![0; (bytes as usize).div_ceil(size_of::<usize>())])
}
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}
fn utf16(value: &[u16]) -> String {
    String::from_utf16_lossy(value.split(|unit| *unit == 0).next().unwrap_or_default())
}

fn read_wide(buffer: &[usize], value: *const u16) -> io::Result<String> {
    let bytes = size_of_val(buffer);
    let offset = (value as usize)
        .checked_sub(buffer.as_ptr() as usize)
        .filter(|offset| *offset < bytes && offset % 2 == 0)
        .ok_or_else(|| io::Error::other("打印队列返回了无效名称。"))?;
    let units = unsafe {
        std::slice::from_raw_parts(
            buffer.as_ptr().cast::<u8>().add(offset).cast::<u16>(),
            (bytes - offset) / 2,
        )
    };
    Ok(utf16(units))
}

fn win_error(action: &str) -> io::Error {
    io::Error::other(format!("{action}：{}", io::Error::last_os_error()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn usb_presence_is_specific_to_the_bound_port() {
        let original = "USBPRINT\\EPSON\\1&USB002".to_string();
        let other = "USBPRINT\\EPSON\\2&USB001".to_string();
        let known = vec![original.clone(), other.clone()];
        assert_eq!(
            super::port_problem("USB002", &known, &[other]),
            Some("USB 未连接")
        );
        assert_eq!(
            super::port_problem("usb002", &known, std::slice::from_ref(&original)),
            None
        );
        assert_eq!(
            super::port_problem("USB002", &known, &["other&USB002".into()]),
            Some("USB 连接待确认")
        );
        assert_eq!(
            super::port_problem("USB02", &known, &[]),
            Some("USB 连接待确认")
        );
        assert_eq!(super::usb_problem("network", "WSD-123", false), None);
    }
    use super::*;

    #[test]
    fn crop_and_duplex_accounting() {
        let mut o = Options {
            nup: 2,
            crop: Some([0.1, 0.2, 0.5, 0.4]),
            ..Default::default()
        };
        let s = usage(5, &o, 3, true, (210., 297.), false);
        assert_eq!((s.pages, s.sides, s.sheets), (15, 9, 6));
        let (bitmap, w, h) = prepared(
            Page {
                pixels: image::RgbaImage::new(100, 50),
                width_mm: 100.,
                height_mm: 50.,
            },
            &o,
            100.,
            50.,
        );
        assert_eq!(bitmap.dimensions(), (50, 20));
        assert_eq!((w, h), (50., 20.));
        o.crop = Some([0.9, 0.5, 0.2, 0.6]);
        assert!(o.validate("office").is_err());
    }
    #[test]
    fn trim_rotate_and_imposition() {
        let mut pixels = image::RgbaImage::from_pixel(100, 50, image::Rgba([255; 4]));
        for x in 10..90 {
            for y in 20..30 {
                pixels.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
        let mut o = Options {
            trim: true,
            auto_rotate: true,
            nup: 2,
            ..Default::default()
        };
        let (bitmap, w, h) = prepared(
            Page {
                pixels,
                width_mm: 100.,
                height_mm: 50.,
            },
            &o,
            20.,
            80.,
        );
        assert_eq!(bitmap.dimensions(), (12, 82));
        assert_eq!((w, h), (12., 82.));
        assert!(o.validate("Office").is_ok());
        o.nup = 3;
        assert!(o.validate("Office").is_err());
    }
    #[test]
    fn selected_pages_are_checked_before_delivery() {
        let mut opt = Options::default();
        assert_eq!(opt.indices(3).unwrap(), vec![0, 1, 2]);
        opt.pages = vec![1, 3];
        assert_eq!(opt.indices(3).unwrap(), vec![0, 2]);
        for bad in [vec![0], vec![2, 2], vec![4]] {
            opt.pages = bad;
            assert!(opt.indices(3).is_err());
        }
    }

    #[test]
    fn manual_gap_changes_only_the_supported_label_setup() {
        let mut options = Options {
            width: Some(100.0),
            height: Some(30.0),
            gap: Some(2.5),
            ..Options::default()
        };
        assert!(options.validate("HPRT Q5").is_ok());
        assert!(options.validate("Q5 copy").is_ok());
        options.gap = Some(25.5);
        assert!(options.validate("HPRT Q5").is_err());
        let header = |gap| String::from_utf8(q5_setup(100.0, 30.0, gap).unwrap()).unwrap();
        assert!(header(None).starts_with("SIZE 100.0 mm,30.0 mm\r\nDIRECTION"));
        assert!(header(Some(2.5)).contains("\r\nGAP 2.50 mm,0 mm\r\n"));
        assert!(header(Some(0.0)).contains("\r\nGAP 0,0\r\n"));
    }

    #[test]
    fn label_offsets_shift_the_actual_print_dots() {
        let options = Options {
            scaling: Scaling::Actual,
            offset_x: 0.5,
            offset_y: -0.5,
            ..Options::default()
        };
        let page = Page {
            pixels: image::RgbaImage::from_pixel(2, 2, image::Rgba([0, 0, 0, 255])),
            width_mm: 0.25,
            height_mm: 0.25,
        };
        let mut raw = Vec::new();
        write_q5_page(&mut raw, page, &options, 1, 2.0, 2.0).unwrap();
        let start = b"CLS\r\nBITMAP 0,0,2,16,0,";
        assert!(raw.starts_with(start));
        let mut expected = [255; 32];
        expected[7] = 0xe7;
        expected[9] = 0xe7;
        assert_eq!(&raw[start.len()..start.len() + 32], &expected);
    }
}
