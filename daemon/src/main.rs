// standard crates
use std::env;
#[cfg(windows)]
use std::ffi::OsString;

// internal crates
use miru_daemon::app::launch::launch;
use miru_daemon::cli;
use miru_daemon::disk;
use miru_daemon::logs;
use miru_daemon::privilege;
use miru_daemon::provisioning::{check, display, provision, reprovision};
use miru_daemon::shutdown::{Latch, RunOutcome};
use miru_daemon::version;
#[cfg(windows)]
use miru_daemon::windows;

// external crates
#[cfg(unix)]
use tokio::signal::unix::signal;
use tracing::info;
#[cfg(windows)]
use windows_service::define_windows_service;

fn main() {
    let cli_args = cli::Args::parse(&env::args().collect::<Vec<String>>());

    if cli_args.display_version {
        println!("{}", version::format());
        return;
    }

    display::enable_ansi();

    if let Err(err) = privilege::verify_effective_user("miru") {
        eprintln!("miru-agent: {err}");
        std::process::exit(1);
    }

    let layout = disk::Layout::default();

    if let Some(provision_args) = cli_args.provision_args {
        if provision_args.check {
            std::process::exit(check::run(&layout));
        }

        exit_if_failed(runtime().block_on(provision::run(&layout, provision_args)));
        return;
    }

    if let Some(reprovision_args) = cli_args.reprovision_args {
        exit_if_failed(runtime().block_on(reprovision::run(&layout, reprovision_args)));
        return;
    }

    launch_agent(cli_args.console);
}

fn launch_agent(console: bool) {
    #[cfg(windows)]
    if !console {
        run_agent_as_windows_service();
        return;
    }
    let _ = console;
    exit_if_failed(runtime().block_on(run_agent_in_foreground()));
}

fn exit_if_failed(outcome: RunOutcome) {
    if outcome == RunOutcome::Failed {
        std::process::exit(1);
    }
}

async fn run_agent_in_foreground() -> RunOutcome {
    let latch = Latch::new();
    let relay = latch.clone();
    tokio::spawn(async move {
        await_shutdown_signal().await;
        relay.trigger();
    });
    launch(&disk::Layout::default(), logs::Options::default(), latch).await
}

#[cfg(windows)]
fn run_agent_as_windows_service() {
    if let Err(err) = windows::scm::dispatch(ffi_service_main) {
        eprintln!("miru-agent: {err}");
        std::process::exit(1);
    }
}

// Generates `ffi_service_main`, the `extern "system"` thunk the SCM calls
// (`lpServiceProc`). It parses the Win32 argv and forwards to
// `windows_service_main`. `dispatch` registers that thunk with
// StartServiceCtrlDispatcher; we cannot pass `windows_service_main` itself
// because the SCM requires the C ABI.
#[cfg(windows)]
define_windows_service!(ffi_service_main, windows_service_main);

#[cfg(windows)]
fn windows_service_main(_args: Vec<OsString>) {
    windows::scm::run(windows_service_body);
}

// A service has no console, so it logs to the rolling file only.
#[cfg(windows)]
fn windows_service_body(latch: Latch) -> RunOutcome {
    let options = logs::Options {
        stdout: false,
        ..Default::default()
    };
    runtime().block_on(launch(&disk::Layout::default(), options, latch))
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to build tokio runtime")
}

#[cfg(windows)]
async fn await_shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    info!("received ctrl-c, shutting down...");
}

#[cfg(unix)]
async fn await_shutdown_signal() {
    let mut sigterm = signal(tokio::signal::unix::SignalKind::terminate()).unwrap();
    let mut sigint = signal(tokio::signal::unix::SignalKind::interrupt()).unwrap();

    tokio::select! {
        _ = sigterm.recv() => {
            info!("SIGTERM received, shutting down...");
        }
        _ = sigint.recv() => {
            info!("SIGINT received, shutting down...");
        }
        _ = tokio::signal::ctrl_c() => {
            info!("received ctrl-c, shutting down...");
        }
    }
}
