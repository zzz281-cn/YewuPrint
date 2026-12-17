use std::{fmt, io, ptr};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT, CM_Get_Device_ID_List_SizeW,
    CM_Get_Device_ID_ListW, CR_BUFFER_SMALL, CR_SUCCESS,
};
use windows_sys::Win32::Graphics::Printing::{
    AbortPrinter, ClosePrinter, DOC_INFO_1W, EndDocPrinter, EndPagePrinter, GetJobW, GetPrinterW,
    JOB_INFO_1W, JOB_STATUS_COMPLETE, JOB_STATUS_DELETED, JOB_STATUS_PRINTED, OpenPrinterW,
    PRINTER_ATTRIBUTE_WORK_OFFLINE, PRINTER_HANDLE, PRINTER_INFO_2W, PRINTER_STATUS_ERROR,
    PRINTER_STATUS_OFFLINE, PRINTER_STATUS_PAPER_JAM, PRINTER_STATUS_PAPER_OUT,
    PRINTER_STATUS_PAUSED, StartDocPrinterW, StartPagePrinter, WritePrinter,
};

pub const QUEUE: &str = "HPRT Q5";
pub const CALIBRATE_GAP: &[u8] = b"GAPDETECT\r\n";
const Q5_USB_PRINT_ID: &str = "USBPRINT\\HPRTQ5\\";
const BLOCKED_STATUS: u32 = PRINTER_STATUS_OFFLINE
    | PRINTER_STATUS_PAUSED
    | PRINTER_STATUS_ERROR
    | PRINTER_STATUS_PAPER_OUT
    | PRINTER_STATUS_PAPER_JAM;

pub struct Printer(PRINTER_HANDLE);
#[derive(Debug, PartialEq, Eq)]
pub enum JobState {
    Active,
    Printed,
    Deleted,
    Missing,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Binding {
    port: String,
    pub(crate) present: bool,
    blocked: bool,
    status: u32,
    pub jobs: u32,
}

impl Binding {
    pub fn can_submit(&self) -> bool {
        self.present && !self.blocked
    }
}

impl fmt::Display for Binding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{QUEUE}: port={} usb_present={} queue_blocked={} status=0x{:08x} jobs={}",
            self.port, self.present, self.blocked, self.status, self.jobs
        )
    }
}

impl Printer {
    #[allow(dead_code)]
    pub fn open() -> io::Result<Self> {
        Self::named(QUEUE)
    }

    pub fn named(queue: &str) -> io::Result<Self> {
        let name = wide(queue);
        let mut handle = PRINTER_HANDLE::default();
        // The queue name remains valid for the call. The resulting handle is owned by Self.
        if unsafe { OpenPrinterW(name.as_ptr(), &mut handle, ptr::null()) } == 0 {
            return Err(win_error("OpenPrinterW"));
        }
        Ok(Self(handle))
    }

    pub fn binding(&self) -> io::Result<Binding> {
        let buffer = spooler_buffer(|data, len, needed| unsafe {
            GetPrinterW(self.0, 2, data, len, needed)
        })?;
        if buffer.len() * size_of::<usize>() < size_of::<PRINTER_INFO_2W>() {
            return Err(io::Error::other(
                "GetPrinterW returned incomplete queue information",
            ));
        }
        // Level 2 returns PRINTER_INFO_2W and the strings it points to in the aligned buffer.
        let info = unsafe { &*buffer.as_ptr().cast::<PRINTER_INFO_2W>() };
        let port = spooler_string(&buffer, info.pPortName)?;
        let driver = spooler_string(&buffer, info.pDriverName)?;
        if !driver.eq_ignore_ascii_case(QUEUE) || !is_usb_port(&port) {
            return Err(io::Error::other(
                "Expected the HPRT Q5 driver on a single Windows USB port",
            ));
        }
        Ok(Binding {
            present: q5_present_on_port(&port)?,
            blocked: info.Status & BLOCKED_STATUS != 0
                || info.Attributes & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0,
            status: info.Status,
            port,
            jobs: info.cJobs,
        })
    }

    pub fn submit(
        &self,
        title: &str,
        data: &[u8],
        record_job_id: impl FnOnce(u32) -> io::Result<()>,
    ) -> io::Result<u32> {
        self.submit_repeated(title, data, 1, record_job_id)
    }

    pub fn submit_repeated(
        &self,
        title: &str,
        data: &[u8],
        repeat: u16,
        record_job_id: impl FnOnce(u32) -> io::Result<()>,
    ) -> io::Result<u32> {
        let title = wide(title);
        let raw = wide("RAW");
        let info = DOC_INFO_1W {
            pDocName: title.as_ptr().cast_mut(),
            pOutputFile: ptr::null_mut(),
            pDatatype: raw.as_ptr().cast_mut(),
        };
        let size = u32::try_from(data.len()).map_err(io::Error::other)?;
        // Winspool copies the document metadata. Both wide strings outlive this call.
        let id = unsafe { StartDocPrinterW(self.0, 1, &info) };
        if id == 0 {
            return Err(win_error("StartDocPrinterW"));
        }
        let result = (|| {
            record_job_id(id)?;
            if unsafe { StartPagePrinter(self.0) } == 0 {
                return Err(win_error("StartPagePrinter"));
            }
            for _ in 0..repeat {
                let mut written = 0;
                if unsafe { WritePrinter(self.0, data.as_ptr().cast(), size, &mut written) } == 0 {
                    return Err(win_error("WritePrinter"));
                }
                if written != size {
                    return Err(io::Error::other(format!(
                        "WritePrinter accepted {written}/{size} bytes"
                    )));
                }
            }
            if unsafe { EndPagePrinter(self.0) } == 0 {
                return Err(win_error("EndPagePrinter"));
            }
            Ok(())
        })();
        if let Err(error) = result {
            // Abort only our still-open document. Its receipt stays pending for inspection.
            unsafe { AbortPrinter(self.0) };
            return Err(error);
        }
        if unsafe { EndDocPrinter(self.0) } == 0 {
            return Err(win_error("EndDocPrinter"));
        }
        Ok(id)
    }

    #[allow(dead_code)] // Used by the standalone hardware probe.
    pub fn job_active(&self, id: u32, title: &str) -> io::Result<bool> {
        Ok(self.job_state(id, title)? == JobState::Active)
    }
    pub fn job_state(&self, id: u32, title: &str) -> io::Result<JobState> {
        let result = spooler_buffer(|data, len, needed| unsafe {
            GetJobW(self.0, id, 1, data, len, needed)
        });
        let buffer = match result {
            Ok(buffer) => buffer,
            // Windows returns ERROR_INVALID_PARAMETER after this job leaves the queue.
            Err(error) if matches!(error.raw_os_error(), Some(2 | 87)) => {
                return Ok(JobState::Missing);
            }
            Err(error) => return Err(error),
        };
        if buffer.len() * size_of::<usize>() < size_of::<JOB_INFO_1W>() {
            return Err(io::Error::other(
                "GetJobW returned incomplete job information",
            ));
        }
        // Level 1 returns JOB_INFO_1W; the document name also lives in this buffer.
        let info = unsafe { &*buffer.as_ptr().cast::<JOB_INFO_1W>() };
        let name = spooler_string(&buffer, info.pDocument)?;
        Ok(if name != title {
            JobState::Missing
        } else if info.Status & JOB_STATUS_PRINTED != 0 {
            JobState::Printed
        } else if info.Status & JOB_STATUS_DELETED != 0 {
            JobState::Deleted
        } else if info.Status & JOB_STATUS_COMPLETE != 0 {
            JobState::Printed
        } else {
            JobState::Active
        })
    }
}

impl Drop for Printer {
    fn drop(&mut self) {
        unsafe { ClosePrinter(self.0) };
    }
}

fn spooler_buffer(call: impl Fn(*mut u8, u32, &mut u32) -> i32) -> io::Result<Vec<usize>> {
    let mut needed = 0;
    call(ptr::null_mut(), 0, &mut needed);
    let error = io::Error::last_os_error();
    if needed == 0 || error.raw_os_error() != Some(122) {
        return Err(error);
    }
    let mut buffer = vec![0usize; (needed as usize).div_ceil(size_of::<usize>())];
    if call(buffer.as_mut_ptr().cast(), needed, &mut needed) == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(buffer)
}

fn spooler_string(buffer: &[usize], string: *const u16) -> io::Result<String> {
    let offset = (string as usize).checked_sub(buffer.as_ptr() as usize);
    let bytes = size_of_val(buffer);
    let Some(offset) = offset.filter(|offset| *offset < bytes && *offset % 2 == 0) else {
        return Err(io::Error::other("Invalid spooler string pointer"));
    };
    // The range is aligned and entirely within the initialized spooler buffer.
    let utf16 = unsafe {
        std::slice::from_raw_parts(
            buffer.as_ptr().cast::<u8>().add(offset).cast(),
            (bytes - offset) / 2,
        )
    };
    let length = utf16
        .iter()
        .position(|value| *value == 0)
        .ok_or_else(|| io::Error::other("Unterminated spooler string"))?;
    String::from_utf16(&utf16[..length]).map_err(io::Error::other)
}

fn q5_present_on_port(port: &str) -> io::Result<bool> {
    Ok(usb_printer_ids(true)?.iter().any(|id| {
        let id = id.to_ascii_uppercase();
        id.starts_with(Q5_USB_PRINT_ID)
            && id
                .rsplit_once('&')
                .is_some_and(|(_, suffix)| suffix.eq_ignore_ascii_case(port))
    }))
}

pub fn usb_printer_ids(present_only: bool) -> io::Result<Vec<String>> {
    let filter = wide("USBPRINT");
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR
        | if present_only {
            CM_GETIDLIST_FILTER_PRESENT
        } else {
            0
        };
    for _ in 0..3 {
        let mut count = 0;
        let result = unsafe { CM_Get_Device_ID_List_SizeW(&mut count, filter.as_ptr(), flags) };
        if result != CR_SUCCESS {
            return Err(io::Error::other(format!(
                "Query USBPRINT size: CONFIGRET {result}"
            )));
        }
        let mut ids = vec![0u16; count as usize];
        let result =
            unsafe { CM_Get_Device_ID_ListW(filter.as_ptr(), ids.as_mut_ptr(), count, flags) };
        if result == CR_BUFFER_SMALL {
            continue; // The present device list can grow during a hot-plug.
        }
        if result != CR_SUCCESS {
            return Err(io::Error::other(format!(
                "Query present USBPRINT devices: CONFIGRET {result}"
            )));
        }
        return Ok(ids
            .split(|value| *value == 0)
            .filter(|id| !id.is_empty())
            .map(String::from_utf16_lossy)
            .collect());
    }
    Err(io::Error::other(
        "The USBPRINT device list changed repeatedly",
    ))
}

pub fn is_usb_port(port: &str) -> bool {
    let port = port.to_ascii_uppercase();
    port.strip_prefix("USB").is_some_and(|number| {
        !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

fn win_error(name: &str) -> io::Error {
    io::Error::other(format!("{name}: {}", io::Error::last_os_error()))
}
