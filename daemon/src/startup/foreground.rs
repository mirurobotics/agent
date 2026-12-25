// internal crates
use crate::app::launch::launch;
use crate::disk::Layout;
use crate::logs;
use crate::shutdown::{Latch, RunOutcome};

// external crates
#[cfg(unix)]
use tokio::signal::unix::signal;
use tracing::info;

pub(super) async fn run(layout: &Layout, log_options: logs::Options) -> RunOutcome {
    let latch = Latch::new();
    let relay = latch.clone();
    tokio::spawn(async move {
        await_shutdown_signal().await;
        relay.trigger();
    });
    launch(layout, log_options, latch).await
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
