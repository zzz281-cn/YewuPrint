use crate::document::{Document, Page};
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

#[derive(Serialize)]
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
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Options {
    pub paper: Option<u16>,
    pub landscape: Option<bool>,
    pub color: Option<bool>,
    pub duplex: Option<bool>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub rotation: u16,
    pub scaling: Scaling,
    pub gap: Option<f64>,
    pub offset_x: f64,
    pub offset_y: f64,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scaling {
    #[default]
    Fit,
    Actual,
    Fill,
}

impl Options {
    pub fn validate(&self, queue: &str) -> io::Result<()> {
        if !matches!(self.rotation, 0 | 90 | 180 | 270)
            || !matches!((self.width, self.height), (None, None) | (Some(_), Some(_)))
            || [self.width, self.height]
                .into_iter()
                .flatten()
                .any(|x| !(12.0..=420.0).contains(&x))
        {
            return Err(io::Error::other("纸张尺寸或内容旋转无效。"));
        }
        if [self.offset_x, self.offset_y]
            .iter()
            .any(|mm| !(-50.0..=50.0).contains(mm))
        {
            return Err(io::Error::other("位置偏移必须在 −50 到 50 mm 之间。"));
        }
        if let Some(gap) = self.gap {
            if queue != crate::q5_usb::QUEUE || self.width.is_none() {
                return Err(io::Error::other("手动间隙仅适用于汉印 Q5 的自定义标签。"));
            }
            if !(0.0..=25.4).contains(&gap) {
                return Err(io::Error::other("标签间隙必须在 0 到 25.4 mm 之间。"));
            }
        }
        Ok(())
    }
}

struct Printer {
    handle: PRINTER_HANDLE,
    name: Vec<u16>,
}

pub(crate) struct QueueLink {
    pub port: String,
    pub status: u32,
    pub work_offline: bool,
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

    fn info(&self) -> io::Result<(String, bool)> {
        let link = self.link()?;
        let offline = link.status
            & (PRINTER_STATUS_OFFLINE
                | PRINTER_STATUS_PAUSED
                | PRINTER_STATUS_ERROR
                | PRINTER_STATUS_PAPER_OUT
                | PRINTER_STATUS_PAPER_JAM)
            != 0
            || link.work_offline;
        Ok((link.port, offline))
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

pub fn capabilities(name: &str) -> io::Result<Capabilities> {
    let printer = Printer::open(name)?;
    let (port, offline) = printer.info()?;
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
        manual_gap: name == crate::q5_usb::QUEUE,
    })
}

pub fn deliver(
    name: &str,
    title: &str,
    options: &Options,
    copies: u16,
    file: &Document,
    started: impl FnOnce(u32) -> io::Result<()>,
) -> io::Result<u32> {
    options.validate(name)?;
    if name == crate::q5_usb::QUEUE
        && let (Some(width), Some(height)) = (options.width, options.height)
    {
        return q5_label(title, options, copies, file, width, height, started);
    }
    let printer = Printer::open(name)?;
    let (mode, repeat) = printer.devmode(options, copies)?;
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
    let page_count = file.pages()?;
    if repeat > 1 && options.duplex == Some(true) && page_count % 2 == 1 {
        return Err(io::Error::other(
            "此驱动无法同时应用多份和双面，请使用一份重试。",
        ));
    }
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
        for _ in 0..repeat {
            for index in 0..page_count {
                let page = file.page(index)?;
                if unsafe { StartPage(dc.0) } <= 0 {
                    return Err(win_error("无法开始打印页面"));
                }
                dc.paint(page, options)?;
                if unsafe { EndPage(dc.0) } <= 0 {
                    return Err(win_error("页面交付失败"));
                }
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
    Ok(id as u32)
}

fn q5_label(
    title: &str,
    options: &Options,
    copies: u16,
    file: &Document,
    width: f64,
    height: f64,
    started: impl FnOnce(u32) -> io::Result<()>,
) -> io::Result<u32> {
    if width > 104.0
        || height > 200.0
        || options.duplex == Some(true)
        || options.color == Some(true)
    {
        return Err(io::Error::other(
            "Q5 自定义标签支持最大 104 × 200 mm 的黑白单面打印。",
        ));
    }
    let printer = crate::q5_usb::Printer::open()?;
    // The USB binding identifies the original Q5 queue. Windows still owns spooling and USB delivery.
    let binding = printer.binding()?;
    if !binding.can_submit() {
        return Err(io::Error::other("请连接 Q5 并检查纸张，然后重新提交。"));
    }
    let mut raw = q5_setup(width, height, options.gap)?;
    for index in 0..file.pages()? {
        write_q5_page(&mut raw, file.page(index)?, options, copies, width, height)?;
    }
    printer.submit(title, &raw, started)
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
    let (bitmap, width_mm, height_mm) = rotated(page, options.rotation);
    let (dots_x, dots_y) = ((width * 8.0).round() as u32, (height * 8.0).round() as u32);
    let (base_x, base_y) = (width_mm * 8.0, height_mm * 8.0);
    let scale = placement(
        options.scaling,
        f64::from(dots_x) / base_x,
        f64::from(dots_y) / base_y,
    )?;
    let (image_x, image_y) = (base_x * scale, base_y * scale);
    let (left, top) = (
        (f64::from(dots_x) - image_x) / 2.0 + options.offset_x * 8.0,
        (f64::from(dots_y) - image_y) / 2.0 + options.offset_y * 8.0,
    );
    let row = dots_x.div_ceil(8) as usize;
    write!(raw, "CLS\r\nBITMAP 0,0,{row},{dots_y},0,")?;
    let first = raw.len();
    raw.resize(first + row * dots_y as usize, 255);
    for y in 0..dots_y {
        for x in 0..dots_x {
            let (sx, sy) = (
                (f64::from(x) + 0.5 - left) / image_x,
                (f64::from(y) + 0.5 - top) / image_y,
            );
            if !(0.0..1.0).contains(&sx) || !(0.0..1.0).contains(&sy) {
                continue;
            }
            let [r, g, b, a] = bitmap
                .get_pixel(
                    (sx * f64::from(bitmap.width())) as u32,
                    (sy * f64::from(bitmap.height())) as u32,
                )
                .0;
            let darkness = u32::from(a)
                * (25500 - (30 * u32::from(r) + 59 * u32::from(g) + 11 * u32::from(b)));
            if darkness >= 255 * 12750 {
                raw[first + y as usize * row + x as usize / 8] &= !(0x80 >> (x % 8));
            }
        }
    }
    write!(raw, "\r\nPRINT 1,{copies}\r\n")?;
    Ok(())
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

fn placement(scaling: Scaling, x: f64, y: f64) -> io::Result<f64> {
    let scale = match scaling {
        Scaling::Actual => 1.0,
        Scaling::Fit => x.min(y),
        Scaling::Fill => x.max(y),
    };
    if !scale.is_finite() || scale <= 0.0 {
        return Err(io::Error::other("设备未返回有效的可打印区域。"));
    }
    Ok(scale)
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

    fn paint(&self, page: Page, options: &Options) -> io::Result<()> {
        let (bitmap, width_mm, height_mm) = rotated(page, options.rotation);
        let dpi_x = f64::from(self.cap(LOGPIXELSX).max(1));
        let dpi_y = f64::from(self.cap(LOGPIXELSY).max(1));
        let printable_x = f64::from(self.cap(HORZRES));
        let printable_y = f64::from(self.cap(VERTRES));
        let base_w = width_mm / 25.4 * dpi_x;
        let base_h = height_mm / 25.4 * dpi_y;
        let scale = placement(options.scaling, printable_x / base_w, printable_y / base_h)?;
        let (width, height) = (
            (base_w * scale).round().max(1.0),
            (base_h * scale).round().max(1.0),
        );
        let (center_x, center_y) = if matches!(options.scaling, Scaling::Actual) {
            (
                f64::from(self.cap(PHYSICALWIDTH)) / 2.0 - f64::from(self.cap(PHYSICALOFFSETX)),
                f64::from(self.cap(PHYSICALHEIGHT)) / 2.0 - f64::from(self.cap(PHYSICALOFFSETY)),
            )
        } else {
            (printable_x / 2.0, printable_y / 2.0)
        };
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
                (center_x - width / 2.0 + options.offset_x / 25.4 * dpi_x).round() as i32,
                (center_y - height / 2.0 + options.offset_y / 25.4 * dpi_y).round() as i32,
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
    use super::*;

    #[test]
    fn manual_gap_changes_only_the_supported_label_setup() {
        let mut options = Options {
            width: Some(100.0),
            height: Some(30.0),
            gap: Some(2.5),
            ..Options::default()
        };
        assert!(options.validate("HPRT Q5").is_ok());
        assert!(options.validate("Office printer").is_err());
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
