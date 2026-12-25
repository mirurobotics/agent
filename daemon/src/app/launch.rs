// standard crates
use std::future::Future;
use std::ops::ControlFlow;

// internal crates
use crate::app::{
    await_activation::{await_activation, Outcome},
    options::{AppOptions, StorageOptions},
    run::run,
    upgrade,
};
use crate::disk;
use crate::filesys::files;
use crate::http;
use crate::logs;
use crate::mqtt::options::{ConnectAddress, Protocol};
use crate::network::BackendHost;
use crate::server;
use crate::shutdown::{Latch, RunOutcome};
use crate::version;
use crate::workers::mqtt;

// external crates
use tracing::{error, info, warn};

pub async fn launch(layout: &disk::Layout, log_options: logs::Options, latch: Latch) -> RunOutcome {
    let log_guard = match logs::init(log_options) {
        Ok(guard) => guard,
        Err(err) => {
            eprintln!("Failed to initialize logging: {err}");
            return RunOutcome::Failed;
        }
    };

    let settings = match await_settings(layout, &latch).await {
        ControlFlow::Continue(settings) => settings,
        ControlFlow::Break(outcome) => return outcome,
    };

    if let Err(err) = log_guard.reload_level(settings.log_level.clone()) {
        warn!("Failed to apply settings.log_level to running logger: {err}");
    }

    run_app(build_app_options(layout, settings), latch.wait()).await
}

async fn await_settings(
    layout: &disk::Layout,
    latch: &Latch,
) -> ControlFlow<RunOutcome, disk::Settings> {
    match await_activation(layout, tokio::time::sleep, latch.wait()).await {
        Outcome::Activated => {}
        Outcome::ShutdownRequested => return ControlFlow::Break(RunOutcome::Completed),
    }
    reconcile_agent_version(layout, latch).await?;
    read_settings(layout).await
}

async fn reconcile_agent_version(layout: &disk::Layout, latch: &Latch) -> ControlFlow<RunOutcome> {
    let client = match http::Client::new(&get_bootstrap_backend_host(layout).await.as_url()) {
        Ok(client) => client,
        Err(err) => {
            error!("upgrade: failed to construct http client: {err}");
            return ControlFlow::Break(RunOutcome::Failed);
        }
    };
    match upgrade::reconcile(layout, &client, version::VERSION, tokio::time::sleep, latch).await {
        Ok(upgrade::Reconcile::Ready(_)) => ControlFlow::Continue(()),
        Ok(upgrade::Reconcile::Stopped) => ControlFlow::Break(RunOutcome::Completed),
        Err(err) => {
            error!("upgrade: failed to reconcile daemon package version: {err}");
            ControlFlow::Break(RunOutcome::Failed)
        }
    }
}

async fn get_bootstrap_backend_host(layout: &disk::Layout) -> BackendHost {
    if let Ok(settings) = files::read_json::<disk::Settings>(&layout.settings()).await {
        return settings.backend.host;
    }

    disk::Backend::default().host
}

async fn read_settings(layout: &disk::Layout) -> ControlFlow<RunOutcome, disk::Settings> {
    match files::read_json::<disk::Settings>(&layout.settings()).await {
        Ok(settings) => ControlFlow::Continue(settings),
        Err(err) => {
            error!("Unable to read settings file: {}", err);
            ControlFlow::Break(RunOutcome::Failed)
        }
    }
}

fn build_app_options(layout: &disk::Layout, settings: disk::Settings) -> AppOptions {
    let broker_address = ConnectAddress::new_or(
        settings.mqtt_broker.host,
        Protocol::SSL,
        443,
        ConnectAddress::default(),
    );

    AppOptions {
        storage: StorageOptions {
            layout: layout.clone(),
            ..Default::default()
        },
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

async fn run_app(
    options: AppOptions,
    shutdown_signal: impl Future<Output = ()> + Send + 'static,
) -> RunOutcome {
    info!("Running the server with options: {:?}", options);
    match run(options, shutdown_signal).await {
        Ok(()) => RunOutcome::Completed,
        Err(err) => {
            error!("Failed to run the server: {err}");
            RunOutcome::Failed
        }
    }
}

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;
