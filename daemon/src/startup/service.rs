// standard crates
use std::ffi::OsString;

// internal crates
use crate::app::launch::launch;
use crate::disk::Layout;
use crate::logs;
use crate::shutdown::{Latch, RunOutcome};
use crate::startup::{new_runtime, EXIT_FAILURE, EXIT_SUCCESS};
use crate::windows::scm;

// external crates
use windows_service::define_windows_service;

pub fn run_as_service() -> i32 {
    if let Err(err) = scm::dispatch(ffi_service_main) {
        eprintln!("miru-agent: {err}");
        return EXIT_FAILURE;
    }
    EXIT_SUCCESS
}

// Generates `ffi_service_main`, the `extern "system"` thunk the SCM calls
// (`lpServiceProc`). It parses the Win32 argv and forwards to
// `windows_service_main`. `dispatch` registers that thunk with
// StartServiceCtrlDispatcher; we cannot pass `windows_service_main` itself
// because the SCM requires the C ABI.
define_windows_service!(ffi_service_main, windows_service_main);

fn windows_service_main(_args: Vec<OsString>) {
    scm::run(windows_service_body);
}

// A service has no console, so it logs to the rolling file only.
fn windows_service_body(latch: Latch) -> RunOutcome {
    let options = logs::Options {
        stdout: false,
        ..Default::default()
    };
    new_runtime().block_on(launch(&Layout::default(), options, latch))
}
