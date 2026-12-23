// standard crates
use std::future::Future;
use std::sync::Arc;

// internal crates
use crate::app::{
    init_servers::init_local_api_servers,
    init_workers::{
        init_calibration_pull_task, init_data_upload_workers, init_mqtt_worker, init_poller_worker,
        init_token_refresh_worker,
    },
    options::AppOptions,
    shutdown_manager::ShutdownManager,
    state::AppState,
};
use crate::disk::{self, Layout};
use crate::http;
use crate::server::errors::ServerErr;

// external crates
use tokio::sync::broadcast;
use tracing::{error, info};

pub async fn run(
    options: AppOptions,
    shutdown_signal: impl Future<Output = ()> + Send + 'static,
) -> Result<(), ServerErr> {
    info!("Initializing miru daemon...");

    let (shutdown_tx, _shutdown_rx): (tokio::sync::broadcast::Sender<()>, _) =
        tokio::sync::broadcast::channel(1);
    let mut shutdown_manager = ShutdownManager::new(shutdown_tx.clone(), options.lifecycle);

    if let Err(err) = init(&options, shutdown_tx.clone(), &mut shutdown_manager).await {
        error!("Failed to start server: {}", err);
        shutdown_manager.shutdown().await?;
        return Err(err);
    }

    shutdown_signal.await;
    info!("Shutdown signal received, shutting down...");

    drop(shutdown_tx);
    shutdown_manager.shutdown().await
}

// =============================== INITIALIZATION ================================== //
async fn init(
    options: &AppOptions,
    shutdown_tx: broadcast::Sender<()>,
    shutdown_manager: &mut ShutdownManager,
) -> Result<(), ServerErr> {
    remove_stale_discovery_file(&options.storage.layout).await;
    let app_state = init_app_state(options, shutdown_manager).await?;

    init_token_refresh_worker(
        app_state.token_mngr.clone(),
        options.token_refresh_worker.clone(),
        shutdown_manager,
        shutdown_tx.subscribe(),
    )
    .await?;

    init_calibration_pull_task(app_state.clone(), shutdown_manager, shutdown_tx.subscribe())
        .await?;
    init_optional_services(options, &app_state, shutdown_manager, &shutdown_tx).await?;
    init_data_upload_workers(options, &app_state, shutdown_manager, &shutdown_tx).await?;

    Ok(())
}

// the socket server, tcp server, poller, and mqtt worker are each opt-in via AppOptions
async fn init_optional_services(
    options: &AppOptions,
    app_state: &Arc<AppState>,
    shutdown_manager: &mut ShutdownManager,
    shutdown_tx: &broadcast::Sender<()>,
) -> Result<(), ServerErr> {
    if options.enable_socket_server || options.enable_tcp_server {
        init_local_api_servers(options, app_state.clone(), shutdown_manager, shutdown_tx).await?;
    }

    if options.enable_poller {
        init_poller_worker(
            options.poller.clone(),
            app_state.clone(),
            shutdown_manager,
            shutdown_tx.subscribe(),
        )
        .await?;
    }

    if options.enable_mqtt_worker {
        init_mqtt_worker(
            options.mqtt_worker.clone(),
            app_state.clone(),
            shutdown_manager,
            shutdown_tx.subscribe(),
        )
        .await?;
    }

    Ok(())
}

// a discovery file left by a crash or a forced exit would point clients at a
// dead port with a stale token; the tcp server writes a fresh one when it starts
async fn remove_stale_discovery_file(layout: &Layout) {
    if let Err(err) = disk::device_api::remove(&layout.device_api()).await {
        tracing::warn!("Failed to remove stale discovery file: {err}");
    }
}

async fn init_app_state(
    options: &AppOptions,
    shutdown_manager: &mut ShutdownManager,
) -> Result<Arc<AppState>, ServerErr> {
    let (app_state, app_state_handle) = AppState::init(
        &options.storage.layout,
        options.storage.capacities,
        Arc::new(http::Client::new(&options.backend_host.as_url())?),
        options.dpl_retry_policy,
    )
    .await?;
    let app_state = Arc::new(app_state);
    shutdown_manager.with_app_state(app_state.clone(), Box::pin(app_state_handle))?;

    Ok(app_state)
}
