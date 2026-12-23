// standard crates
use std::sync::Arc;

// internal crates
use crate::app::{shutdown_manager::ShutdownManager, state::AppState};
use crate::authn::{self, TokenManagerExt};
use crate::calibrations;
use crate::server::errors::ServerErr;
use crate::workers::{
    mqtt, poller,
    token_refresh::{run_token_refresh_worker, TokenRefreshWorkerOptions},
};

// external crates
use tokio::sync::broadcast;
use tracing::{error, info};

pub(super) async fn init_token_refresh_worker(
    token_mngr: Arc<authn::TokenManager>,
    options: TokenRefreshWorkerOptions,
    shutdown_manager: &mut ShutdownManager,
    mut shutdown_rx: broadcast::Receiver<()>,
) -> Result<(), ServerErr> {
    info!("Initializing token refresh worker...");

    if let Err(err) = refresh_if_expired(&token_mngr).await {
        error!("Failed to refresh expired token: {}", err);
    }

    let token_refresh_handle = tokio::spawn(async move {
        run_token_refresh_worker(
            &options,
            token_mngr.as_ref(),
            |wait| tokio::time::sleep(wait),
            Box::pin(async move {
                let _ = shutdown_rx.recv().await;
            }),
        )
        .await;
    });
    shutdown_manager.register_handle(
        |mgr| &mut mgr.token_refresh_worker_handle,
        "token_refresh_handle",
        token_refresh_handle,
    )?;
    Ok(())
}

async fn refresh_if_expired(token_mngr: &authn::TokenManager) -> Result<(), ServerErr> {
    let token = token_mngr.get_token().await?;
    if token.is_expired() {
        token_mngr.refresh_token().await?;
    }
    Ok(())
}

// Fills the store with reports an older agent took before this run's upgrade.
pub(super) async fn init_calibration_pull_task(
    app_state: Arc<AppState>,
    shutdown_manager: &mut ShutdownManager,
    mut shutdown_rx: broadcast::Receiver<()>,
) -> Result<(), ServerErr> {
    info!("Starting the calibrations pull...");
    let pull_handle = tokio::spawn(async move {
        let pull = calibrations::pull_latest_until_success(
            &app_state.latest_cals,
            app_state.http_client.as_ref(),
            app_state.token_mngr.as_ref(),
        );
        tokio::select! {
            _ = shutdown_rx.recv() => {}
            _ = pull => {}
        }
    });
    shutdown_manager.register_handle(
        |mgr| &mut mgr.calibrations_pull_handle,
        "calibrations_pull_handle",
        pull_handle,
    )?;
    Ok(())
}

pub(super) async fn init_poller_worker(
    options: poller::Options,
    app_state: Arc<AppState>,
    shutdown_manager: &mut ShutdownManager,
    mut shutdown_rx: broadcast::Receiver<()>,
) -> Result<(), ServerErr> {
    info!("Initializing poller worker...");

    let syncer = app_state.syncer.clone();
    let device_stor = app_state.storage.device.clone();

    let poller_handle = tokio::spawn(async move {
        poller::run(
            &options,
            syncer.as_ref(),
            device_stor.as_ref(),
            tokio::time::sleep,
            Box::pin(async move {
                let _ = shutdown_rx.recv().await;
            }),
        )
        .await;
    });
    shutdown_manager.register_handle(
        |mgr| &mut mgr.poller_worker_handle,
        "poller_handle",
        poller_handle,
    )?;
    Ok(())
}

pub(super) async fn init_mqtt_worker(
    options: mqtt::Options,
    app_state: Arc<AppState>,
    shutdown_manager: &mut ShutdownManager,
    mut shutdown_rx: broadcast::Receiver<()>,
) -> Result<(), ServerErr> {
    info!("Initializing mqtt worker...");

    let token_mngr = app_state.token_mngr.clone();
    let syncer = app_state.syncer.clone();
    let device_stor = app_state.storage.device.clone();

    let mqtt_handle = tokio::spawn(async move {
        mqtt::run(
            &options,
            token_mngr.as_ref(),
            syncer.as_ref(),
            device_stor.as_ref(),
            tokio::time::sleep,
            Box::pin(async move {
                let _ = shutdown_rx.recv().await;
            }),
        )
        .await;
    });
    shutdown_manager.register_handle(
        |mgr| &mut mgr.mqtt_worker_handle,
        "mqtt_handle",
        mqtt_handle,
    )?;
    Ok(())
}
