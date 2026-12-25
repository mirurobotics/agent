// standard crates
use std::env;
#[cfg(windows)]
use std::ffi::OsString;

// internal crates
use miru_daemon::app::await_activation::{await_activation, Outcome};
use miru_daemon::app::run::run;
use miru_daemon::app::{options::AppOptions, upgrade};
use miru_daemon::cli;
use miru_daemon::disk;
use miru_daemon::filesys::files;
use miru_daemon::http;
use miru_daemon::logs;
use miru_daemon::mqtt::options::{ConnectAddress, Protocol};
use miru_daemon::network::BackendHost;
use miru_daemon::privilege;
use miru_daemon::provisioning::{check, display, provision, reprovision};
use miru_daemon::server;
use miru_daemon::shutdown::{Latch, RunOutcome};
use miru_daemon::version;
#[cfg(windows)]
use miru_daemon::windows;
use miru_daemon::workers::mqtt;

// external crates
#[cfg(unix)]
use tokio::signal::unix::signal;
use tracing::{error, info};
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

fn exit_if_failed(exit_code: i32) {
    if exit_code != 0 {
        std::process::exit(exit_code);
    }
}

fn launch_agent(console: bool) {
    #[cfg(windows)]
    if !console {
        run_agent_as_windows_service();
        return;
    }
    let _ = console;
    if runtime().block_on(run_agent_in_foreground()) == RunOutcome::Failed {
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
    run_agent(logs::Options::default(), latch).await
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
    runtime().block_on(run_agent(options, latch))
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to build tokio runtime")
}

async fn run_agent(log_options: logs::Options, latch: Latch) -> RunOutcome {
    let layout = disk::Layout::default();

    let log_guard = match logs::init(log_options) {
        Ok(guard) => guard,
        Err(err) => {
            eprintln!("Failed to initialize logging: {err}");
            return RunOutcome::Failed;
        }
    };

    match await_activation(&layout, tokio::time::sleep, latch.wait()).await {
        Outcome::Activated => {}
        Outcome::ShutdownRequested => return RunOutcome::Completed,
    }

    if let AfterReconcile::Exit(outcome) = reconcile_agent_version(&layout, &latch).await {
        return outcome;
    }

    let Some(settings) = read_settings(&layout).await else {
        return RunOutcome::Failed;
    };

    if let Err(err) = log_guard.reload_level(settings.log_level.clone()) {
        tracing::warn!("Failed to apply settings.log_level to running logger: {err}");
    }

    let options = build_app_options(settings);
    info!("Running the server with options: {:?}", options);
    match run(options, latch.wait()).await {
        Ok(()) => RunOutcome::Completed,
        Err(err) => {
            error!("Failed to run the server: {err}");
            RunOutcome::Failed
        }
    }
}

enum AfterReconcile {
    Continue,
    Exit(RunOutcome),
}

async fn reconcile_agent_version(layout: &disk::Layout, latch: &Latch) -> AfterReconcile {
    let client = match http::Client::new(&get_bootstrap_backend_host().await.as_url()) {
        Ok(client) => client,
        Err(err) => {
            error!("upgrade: failed to construct http client: {err}");
            return AfterReconcile::Exit(RunOutcome::Failed);
        }
    };
    match upgrade::reconcile(layout, &client, version::VERSION, tokio::time::sleep, latch).await {
        Ok(upgrade::Reconcile::Ready(_)) => AfterReconcile::Continue,
        Ok(upgrade::Reconcile::Stopped) => AfterReconcile::Exit(RunOutcome::Completed),
        Err(err) => {
            error!("upgrade: failed to reconcile daemon package version: {err}");
            AfterReconcile::Exit(RunOutcome::Failed)
        }
    }
}

async fn read_settings(layout: &disk::Layout) -> Option<disk::Settings> {
    let settings_file = layout.settings();
    match files::read_json::<disk::Settings>(&settings_file).await {
        Ok(settings) => Some(settings),
        Err(err) => {
            error!("Unable to read settings file: {}", err);
            None
        }
    }
}

fn build_app_options(settings: disk::Settings) -> AppOptions {
    let broker_address = ConnectAddress::new_or(
        settings.mqtt_broker.host,
        Protocol::SSL,
        443,
        ConnectAddress::default(),
    );

    AppOptions {
        backend_host: settings.backend.host,
        enable_socket_server: settings.enable_socket_server,
        enable_tcp_server: settings.enable_tcp_server,
        server: server::Options {
            tcp_port: settings.tcp_server.port,
            ..Default::default()
        },
        enable_mqtt_worker: settings.enable_mqtt_worker,
        enable_poller: settings.enable_poller,
        mqtt_worker: mqtt::Options {
            broker_address,
            ..Default::default()
        },
        ..Default::default()
    }
}

async fn get_bootstrap_backend_host() -> BackendHost {
    let settings_file = disk::Layout::default().settings();
    if let Ok(settings) = files::read_json::<disk::Settings>(&settings_file).await {
        return settings.backend.host;
    }

    disk::Backend::default().host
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
