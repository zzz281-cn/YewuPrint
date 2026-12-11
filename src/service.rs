use crate::{
    printer::Printer,
    probe::{self, Command, Label},
};
use std::{
    ffi::OsString,
    fs::OpenOptions,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError, TrySendError},
    },
    time::{Duration, Instant},
};
use windows_service::{
    define_windows_service,
    service::{
        ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
        ServiceType,
    },
    service_control_handler::{self, ServiceControlHandlerResult, ServiceStatusHandle},
    service_dispatcher,
};

const NAME: &str = "PrintHubQ5Probe";
const POLL_INTERVAL: Duration = Duration::from_secs(1);

enum Request {
    Submit(Command),
    Acknowledge,
    Wake,
}

define_windows_service!(service_entry, run);

pub fn dispatch() -> windows_service::Result<()> {
    service_dispatcher::start(NAME, service_entry)
}

fn run(args: Vec<OsString>) {
    let (requests, receiver) = mpsc::sync_channel(1);
    let stopping = Arc::new(AtomicBool::new(false));
    let stop = Arc::clone(&stopping);
    let Ok(status) = service_control_handler::register(NAME, move |event| {
        let request = match event {
            ServiceControl::Interrogate => return ServiceControlHandlerResult::NoError,
            ServiceControl::Stop => {
                stop.store(true, Ordering::Release);
                let _ = requests.try_send(Request::Wake);
                return ServiceControlHandlerResult::NoError;
            }
            ServiceControl::UserEvent(code) if code.to_raw() == 128 => {
                Request::Submit(Command::PrintSample)
            }
            ServiceControl::UserEvent(code) if code.to_raw() == 129 => Request::Acknowledge,
            ServiceControl::UserEvent(code) if code.to_raw() == 130 => {
                Request::Submit(Command::CalibrateGap)
            }
            ServiceControl::UserEvent(code) if code.to_raw() == 131 => {
                Request::Submit(Command::VerifyCalibration)
            }
            _ => return ServiceControlHandlerResult::NotImplemented,
        };
        match requests.try_send(request) {
            Ok(()) => ServiceControlHandlerResult::NoError,
            Err(TrySendError::Full(_)) => ServiceControlHandlerResult::Other(170), // ERROR_BUSY
            Err(TrySendError::Disconnected(_)) => ServiceControlHandlerResult::Other(1062),
        }
    }) else {
        return;
    };

    let result = run_logged(&args, &status, &receiver, &stopping);
    let code = if result.is_ok() { 0 } else { 1 };
    let _ = report(&status, ServiceState::Stopped, code);
}

fn run_logged(
    args: &[OsString],
    status: &ServiceStatusHandle,
    receiver: &mpsc::Receiver<Request>,
    stopping: &AtomicBool,
) -> Result<(), Box<dyn std::error::Error>> {
    let data = std::env::current_exe()?
        .parent()
        .ok_or_else(|| io::Error::other("Missing executable directory"))?
        .join("data");
    let mut log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(data.join("probe.log"))?;
    let receipt = data.join("pending-probe.txt");
    let result = (|| {
        let [_, width, length, gap] = args else {
            return Err(
                io::Error::other("Start the service with width, length and gap in mm").into(),
            );
        };
        let label = Label::parse(width, length, gap)?;
        probe::event(
            &mut log,
            format_args!("service started; 128 = one RAW probe, 129 = review acknowledged"),
        )?;
        if label.uses_gap_sensor() {
            probe::event(
                &mut log,
                format_args!(
                    "gap calibration available; 130 = gap calibration, 131 = verify using printer media"
                ),
            )?;
        }
        if receipt.try_exists()? {
            probe::event(
                &mut log,
                format_args!("previous probe still pending physical review"),
            )?;
        }
        report(status, ServiceState::Running, 0)?;
        let mut prior = None;
        let mut next_poll = Instant::now();
        while !stopping.load(Ordering::Acquire) {
            if Instant::now() >= next_poll {
                let snapshot = match Printer::open().and_then(|printer| printer.binding()) {
                    Ok(binding) => binding.to_string(),
                    Err(error) => format!("queue check failed: {error}"),
                };
                if prior.as_deref() != Some(snapshot.as_str()) {
                    probe::event(&mut log, format_args!("{snapshot}"))?;
                    prior = Some(snapshot);
                }
                next_poll = Instant::now() + POLL_INTERVAL;
            }
            let request =
                receiver.recv_timeout(next_poll.saturating_duration_since(Instant::now()));
            if stopping.load(Ordering::Acquire) {
                break;
            }
            let result = match request {
                Ok(Request::Submit(command)) => probe::submit(&receipt, &label, command, &mut log),
                Ok(Request::Acknowledge) => probe::acknowledge(&receipt, &mut log),
                Ok(Request::Wake) | Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            if let Err(error) = result {
                probe::event(&mut log, format_args!("request failed: {error}"))?;
            }
        }
        probe::event(&mut log, format_args!("service stopped"))?;
        Ok::<_, Box<dyn std::error::Error>>(())
    })();
    if let Err(error) = &result {
        let _ = probe::event(&mut log, format_args!("service error: {error}"));
    }
    result
}

fn report(
    handle: &ServiceStatusHandle,
    current_state: ServiceState,
    code: u32,
) -> windows_service::Result<()> {
    let controls_accepted = if current_state == ServiceState::Running {
        ServiceControlAccept::STOP
    } else {
        ServiceControlAccept::empty()
    };
    handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state,
        controls_accepted,
        exit_code: ServiceExitCode::Win32(code),
        checkpoint: 0,
        wait_hint: Duration::ZERO,
        process_id: None,
    })
}
