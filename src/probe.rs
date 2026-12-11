use crate::printer::Printer;
use std::{
    ffi::OsStr,
    fmt,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy)]
pub enum Command {
    PrintSample,
    CalibrateGap,
    VerifyCalibration,
}

impl Command {
    fn payload(self, label: &Label, reference: &str) -> io::Result<String> {
        match self {
            Self::PrintSample => Ok(label.render(reference)),
            Self::CalibrateGap if label.uses_gap_sensor() => {
                Ok(String::from_utf8_lossy(crate::printer::CALIBRATE_GAP).into_owned())
            }
            Self::VerifyCalibration if label.uses_gap_sensor() => Ok(label.sample(reference)),
            _ => Err(io::Error::other("Gap calibration requires gap label stock")),
        }
    }
}

pub struct Label {
    width_mm: f64,
    length_mm: f64,
    gap_mm: f64,
}

impl Label {
    pub fn parse(width: &OsStr, length: &OsStr, gap: &OsStr) -> io::Result<Self> {
        Ok(Self {
            width_mm: dimension(width, 20.0, 104.0)?,
            length_mm: dimension(length, 20.0, 200.0)?,
            gap_mm: dimension(gap, 0.0, 12.0)?,
        })
    }

    pub fn render(&self, reference: &str) -> String {
        format!(
            "SIZE {:.1} mm,{:.1} mm\r\nGAP {:.1} mm,0 mm\r\n{}",
            self.width_mm,
            self.length_mm,
            self.gap_mm,
            self.sample(reference),
        )
    }

    pub fn uses_gap_sensor(&self) -> bool {
        self.gap_mm > 0.0
    }

    fn sample(&self, reference: &str) -> String {
        // Q5 probe target: 203 dpi, eight printer dots per millimetre.
        let right = (self.width_mm * 8.0).round() as u32 - 25;
        let bottom = (self.length_mm * 8.0).round() as u32 - 25;
        let ruler = if self.width_mm >= 60.0 { 400 } else { 100 };
        format!(
            "DIRECTION 0\r\n\
             CLS\r\nBOX 24,24,{right},{bottom},2\r\n\
             TEXT 34,42,\"1\",0,1,1,\"{reference}\"\r\n\
             BAR 34,90,{ruler},2\r\nPRINT 1,1\r\n",
        )
    }
}

pub fn submit(
    path: &Path,
    label: &Label,
    command: Command,
    log: &mut impl Write,
) -> io::Result<()> {
    let (prefix, description, inspection) = match command {
        Command::PrintSample => ("Q5", "RAW job", "confirm actual paper output"),
        Command::CalibrateGap => (
            "Q5-CAL",
            "gap calibration job",
            "check feed off the printer",
        ),
        Command::VerifyCalibration => (
            "Q5-CAL-CHECK",
            "calibration test job",
            "confirm the test label alignment",
        ),
    };
    let reference = format!("{prefix}-{}", timestamp_ms());
    let payload = command.payload(label, &reference)?;
    let printer = Printer::open()?;
    let binding = printer.binding()?;
    if !binding.can_submit() {
        return Err(io::Error::other(format!("No probe submitted. {binding}")));
    }
    if binding.jobs != 0 {
        return Err(io::Error::other(
            "Wait for existing Windows queue jobs to finish",
        ));
    }
    let mut receipt = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                io::Error::other("A previous probe still needs physical review (control 129)")
            } else {
                error
            }
        })?;
    // Reserve this probe before contacting Windows, including across service restarts.
    writeln!(receipt, "{reference}")?;
    receipt.sync_all()?;
    event(log, format_args!("{reference}: preparing RAW submission"))?;
    let id = printer.submit(&reference, payload.as_bytes(), |id| {
        writeln!(receipt, "{id}")?;
        receipt.sync_all()?;
        event(log, format_args!("{reference}: spooler allocated job {id}"))
    })?;
    event(
        log,
        format_args!(
            "{reference}: Windows accepted {description} {id}; {inspection} before control 129"
        ),
    )
}

pub fn acknowledge(path: &Path, log: &mut impl Write) -> io::Result<()> {
    let text = fs::read_to_string(path)?;
    let mut lines = text.lines();
    let reference = lines.next().unwrap_or_default();
    let printer = Printer::open()?;
    let id = lines.next().and_then(|line| line.parse().ok());
    let active = match id {
        Some(id) => printer.job_active(id, reference)?,
        None => printer.binding()?.jobs > 0,
    };
    if active {
        return Err(io::Error::other(
            "Windows is still handling the probe. Keep the receipt pending",
        ));
    }
    let review = if reference.starts_with("Q5-CAL-CHECK-") {
        "operator reviewed calibration test outcome"
    } else if reference.starts_with("Q5-CAL-") {
        "operator reviewed gap calibration outcome"
    } else {
        "operator reviewed paper outcome"
    };
    event(log, format_args!("{reference}: {review}"))?;
    fs::remove_file(path)
}

pub fn event(log: &mut impl Write, message: fmt::Arguments<'_>) -> io::Result<()> {
    writeln!(log, "{} {message}", timestamp_ms())?;
    log.flush()
}

fn timestamp_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn dimension(value: &OsStr, min: f64, max: f64) -> io::Result<f64> {
    let number = value.to_str().and_then(|value| value.parse::<f64>().ok());
    number
        .filter(|value| (min..=max).contains(value))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Expected a dimension in {min}..={max} mm"),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::{Command, Label};
    use std::ffi::OsStr;

    #[test]
    fn probe_requests_exactly_one_label_with_the_configured_stock() {
        let label = Label::parse(OsStr::new("100"), OsStr::new("30"), OsStr::new("2.5")).unwrap();
        let raw = label.render("Q5-123");
        assert!(raw.starts_with("SIZE 100.0 mm,30.0 mm\r\nGAP 2.5 mm,0 mm\r\n"));
        assert!(raw.contains("BAR 34,90,400,2\r\n"));
        assert_eq!(
            raw.lines()
                .filter(|line| line.starts_with("PRINT "))
                .collect::<Vec<_>>(),
            ["PRINT 1,1"]
        );
    }

    #[test]
    fn rejects_invalid_stock_values() {
        for width in ["0", "105", "NaN", "100\r\nPRINT 99,1"] {
            assert!(Label::parse(OsStr::new(width), OsStr::new("30"), OsStr::new("3")).is_err());
        }
    }

    #[test]
    fn automatic_calibration_purely_asks_the_firmware_to_measure_the_gap() {
        let label = Label::parse("100".as_ref(), "30".as_ref(), "2.5".as_ref()).unwrap();
        let raw = Command::CalibrateGap.payload(&label, "Q5-CAL-123").unwrap();
        assert_eq!(raw, "GAPDETECT\r\n");
        let continuous = Label::parse("100".as_ref(), "30".as_ref(), "0".as_ref()).unwrap();
        assert!(
            Command::CalibrateGap
                .payload(&continuous, "Q5-CAL-123")
                .is_err()
        );
    }

    #[test]
    fn the_verification_label_does_not_replace_the_learned_media_settings() {
        let label = Label::parse("100".as_ref(), "30".as_ref(), "2.5".as_ref()).unwrap();
        let raw = Command::VerifyCalibration
            .payload(&label, "Q5-123")
            .unwrap();
        assert!(
            !raw.lines()
                .any(|line| line.starts_with("SIZE ") || line.starts_with("GAP "))
        );
        assert!(raw.ends_with("PRINT 1,1\r\n"));
    }
}
