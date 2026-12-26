// internal crates
use crate::app::launch::launch;
use crate::disk::Layout;
use crate::logs;
use crate::shutdown::{Latch, RunOutcome};

// external crates
#[cfg(unix)]
use tokio::signal::unix::{signal, SignalKind};
#[cfg(unix)]
use tracing::error;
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
    tokio::select! {
        _ = await_signal("SIGTERM", SignalKind::terminate()) => {}
        _ = await_signal("SIGINT", SignalKind::interrupt()) => {}
    }
}

#[cfg(unix)]
async fn await_signal(name: &str, kind: SignalKind) {
    match signal(kind) {
        Ok(mut listener) => {
            listener.recv().await;
            info!("{name} received, shutting down...");
        }
        Err(err) => {
            eprintln!("miru-agent: failed to listen for {name}: {err}");
            error!("failed to listen for {name}: {err}");
            std::future::pending().await
        }
    }
}

#[cfg(all(test, unix))]
#[path = "foreground_tests.rs"]
mod tests;
