//! Windows Service Control Manager (SCM) integration.
//!
//! [`dispatch`] hands the process to the SCM. The binary owns `ServiceMain`
//! (next to the agent body) and calls [`run`] from that callback. [`run`]
//! registers the control handler, reports the
//! `StartPending → Running → StopPending → Stopped` lifecycle, and runs the
//! body. Only [`dispatch`], [`run`], and the [`StatusSink`] impl for
//! [`ServiceStatusHandle`] touch Win32. The control handler only trips the
//! latch; status reports stay in [`run_lifecycle`]. The helpers are
//! private.

// standard crates
use std::time::Duration;

// internal crates
use crate::shutdown::{Latch, RunOutcome};
use crate::trace;
use crate::windows::errors::ScmErr;

// external crates
use tracing::error;
use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{
    self, ServiceControlHandlerResult, ServiceStatusHandle,
};
use windows_service::service_dispatcher;
use windows_sys::Win32::Foundation::ERROR_FAILED_SERVICE_CONTROLLER_CONNECT;

// Must match the installer's `ServiceInstall Name`.
const SERVICE_NAME: &str = "miru-agent";

/// Blocks until the service stops; fails when the process was not started by the SCM.
pub fn dispatch(service_main: extern "system" fn(u32, *mut *mut u16)) -> Result<(), ScmErr> {
    match service_dispatcher::start(SERVICE_NAME, service_main) {
        Ok(()) => Ok(()),
        Err(windows_service::Error::Winapi(ref err))
            if err.raw_os_error() == Some(ERROR_FAILED_SERVICE_CONTROLLER_CONNECT as i32) =>
        {
            Err(ScmErr::NotLaunchedByScm { trace: trace!() })
        }
        Err(source) => Err(ScmErr::Scm {
            source,
            trace: trace!(),
        }),
    }
}

/// Registers the control handler and runs `body` on the SCM's service thread.
pub fn run(body: impl FnOnce(Latch) -> RunOutcome) {
    let latch = Latch::new();
    let handler_latch = latch.clone();
    let handle = match service_control_handler::register(SERVICE_NAME, move |control| {
        handle_control(control, &handler_latch)
    }) {
        Ok(handle) => handle,
        Err(err) => {
            eprintln!("miru-agent: failed to register service control handler: {err}");
            return;
        }
    };
    if let Err(err) = run_lifecycle(&handle, || body(latch)) {
        eprintln!("miru-agent: failed to report service status: {err}");
        error!("failed to report service status: {err}");
    }
}

// Runs on the SCM's handler thread, so it must not block.
fn handle_control(control: ServiceControl, latch: &Latch) -> ServiceControlHandlerResult {
    match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            // lint:allow(funccomment) — status stays `Running` until the body ends, so a long reset isn't timed
            latch.trigger();
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    }
}

fn run_lifecycle<S: StatusSink>(sink: &S, body: impl FnOnce() -> RunOutcome) -> Result<(), ScmErr> {
    sink.report(status(
        ServiceState::StartPending,
        ServiceExitCode::NO_ERROR,
    ))?;
    sink.report(status(ServiceState::Running, ServiceExitCode::NO_ERROR))?;
    let outcome = body();
    let stop_pending = sink.report(status(ServiceState::StopPending, ServiceExitCode::NO_ERROR));
    let stopped = sink.report(status(ServiceState::Stopped, exit_code(outcome)));
    stop_pending.and(stopped)
}

fn status(state: ServiceState, exit_code: ServiceExitCode) -> ServiceStatus {
    const PENDING_WAIT_HINT: Duration = Duration::from_secs(30);

    let controls_accepted = if state == ServiceState::Running {
        ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN
    } else {
        ServiceControlAccept::empty()
    };
    let wait_hint = match state {
        ServiceState::StartPending | ServiceState::StopPending => PENDING_WAIT_HINT,
        _ => Duration::ZERO,
    };
    ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: state,
        controls_accepted,
        exit_code,
        checkpoint: 0,
        wait_hint,
        process_id: None,
    }
}

fn exit_code(outcome: RunOutcome) -> ServiceExitCode {
    match outcome {
        RunOutcome::Completed => ServiceExitCode::NO_ERROR,
        RunOutcome::Failed => ServiceExitCode::ServiceSpecific(1),
    }
}

trait StatusSink {
    fn report(&self, status: ServiceStatus) -> Result<(), ScmErr>;
}

impl StatusSink for ServiceStatusHandle {
    fn report(&self, status: ServiceStatus) -> Result<(), ScmErr> {
        self.set_service_status(status)
            .map_err(|source| ScmErr::Scm {
                source,
                trace: trace!(),
            })
    }
}

#[cfg(test)]
#[path = "scm_tests.rs"]
mod tests;
