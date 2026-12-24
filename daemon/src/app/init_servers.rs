// standard crates
use std::sync::Arc;

// internal crates
use crate::app::{options::AppOptions, shutdown_manager::ShutdownManager, state::AppState};
use crate::disk;
use crate::filesys;
#[cfg(unix)]
use crate::server::unix::serve;
use crate::server::{self, auth::BearerToken, errors::ServerErr, tcp};

// external crates
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tracing::{error, info};

// the local device API is served over a unix socket (unix only) and, when
// enabled, over loopback tcp (all platforms)
pub(super) async fn init_local_api_servers(
    options: &AppOptions,
    app_state: Arc<AppState>,
    shutdown_manager: &mut ShutdownManager,
    shutdown_tx: &broadcast::Sender<()>,
) -> Result<(), ServerErr> {
    #[cfg(windows)]
    if options.enable_socket_server {
        tracing::warn!("enable_socket_server is ignored on windows, which has no unix socket");
    }

    #[cfg(windows)]
    if !options.enable_tcp_server {
        tracing::warn!("tcp server is disabled; the local device API has no transport on windows");
        return Ok(());
    }

    let server_state = Arc::new(server::State {
        storage: app_state.storage.clone(),
        http_client: app_state.http_client.clone(),
        syncer: app_state.syncer.clone(),
        token_mngr: app_state.token_mngr.clone(),
        event_hub: app_state.event_hub.clone(),
        cal_uploader: app_state.cal_uploader.clone(),
        latest_cals: app_state.latest_cals.clone(),
        shutdown_tx: shutdown_tx.clone(),
    });

    #[cfg(unix)]
    if options.enable_socket_server {
        init_socket_server(options, server_state.clone(), shutdown_manager, shutdown_tx).await?;
    }

    if options.enable_tcp_server {
        init_tcp_server(options, server_state, shutdown_manager, shutdown_tx).await?;
    }
    Ok(())
}

#[cfg(unix)]
async fn init_socket_server(
    options: &AppOptions,
    server_state: Arc<server::State>,
    shutdown_manager: &mut ShutdownManager,
    shutdown_tx: &broadcast::Sender<()>,
) -> Result<(), ServerErr> {
    info!("Initializing socket server...");
    let mut shutdown_rx = shutdown_tx.subscribe();
    let handle = serve(&options.server.socket_file, server_state, async move {
        let _ = shutdown_rx.recv().await;
    })
    .await?;
    shutdown_manager.with_socket_server_handle(handle)
}

async fn init_tcp_server(
    options: &AppOptions,
    server_state: Arc<server::State>,
    shutdown_manager: &mut ShutdownManager,
    shutdown_tx: &broadcast::Sender<()>,
) -> Result<(), ServerErr> {
    info!("Initializing tcp server...");
    match start_tcp_server(options, server_state, shutdown_tx).await {
        Ok(server) => shutdown_manager.with_tcp_server_handle(server.handle, server.discovery_file),
        Err(err) => {
            error!("Failed to start tcp server, continuing without it: {err}");
            Ok(())
        }
    }
}

struct TcpServer {
    handle: JoinHandle<Result<(), ServerErr>>,
    discovery_file: filesys::File,
}

// bind, mint this run's bearer token, and publish the port and token in the
// discovery file before serving, so clients never read a port that isn't
// being served
async fn start_tcp_server(
    options: &AppOptions,
    server_state: Arc<server::State>,
    shutdown_tx: &broadcast::Sender<()>,
) -> Result<TcpServer, ServerErr> {
    let bound = tcp::bind(options.server.tcp_port).await?;
    let token = BearerToken::generate()?;
    let discovery_file = options.storage.layout.device_api();
    disk::device_api::write(&discovery_file, bound.port, token.secret()).await?;

    let mut shutdown_rx = shutdown_tx.subscribe();
    let handle = tcp::serve(
        bound.listener,
        bound.port,
        server_state,
        Arc::new(token),
        async move {
            let _ = shutdown_rx.recv().await;
        },
    );
    Ok(TcpServer {
        handle,
        discovery_file,
    })
}
