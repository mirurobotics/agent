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

#[cfg(test)]
mod tests {
    // standard crates
    use std::pin::Pin;

    // internal crates
    use super::*;
    use crate::app::options::LifecycleOptions;
    use crate::deploy::fsm;
    use crate::disk::{Capacities, Layout};
    use crate::filesys::{self, dirs, files, PathExt, WriteOptions};
    use crate::models::Device;
    use crate::server::errors::ShutdownMngrDuplicateArgErr;
    use crate::test_utils::filesys::dirs as test_dirs;
    use crate::trace;

    // external crates
    use tokio::task::JoinHandle;

    #[tokio::test]
    async fn register_handle_rejects_token_refresh_duplicates() {
        let mut shutdown_manager = new_shutdown_manager();

        shutdown_manager
            .register_handle(
                |mgr| &mut mgr.token_refresh_worker_handle,
                "token_refresh_handle",
                spawn_immediate_handle(),
            )
            .unwrap();

        let err = shutdown_manager
            .register_handle(
                |mgr| &mut mgr.token_refresh_worker_handle,
                "token_refresh_handle",
                spawn_immediate_handle(),
            )
            .expect_err("duplicate token refresh handle should error");

        match err {
            ServerErr::ShutdownMngrDuplicateArgErr(err) => {
                assert_eq!(err.arg_name, "token_refresh_handle");
            }
            _ => panic!("expected ShutdownMngrDuplicateArgErr"),
        }
    }

    #[tokio::test]
    async fn register_handle_rejects_poller_duplicates() {
        let mut shutdown_manager = new_shutdown_manager();

        shutdown_manager
            .register_handle(
                |mgr| &mut mgr.poller_worker_handle,
                "poller_handle",
                spawn_immediate_handle(),
            )
            .unwrap();

        let err = shutdown_manager
            .register_handle(
                |mgr| &mut mgr.poller_worker_handle,
                "poller_handle",
                spawn_immediate_handle(),
            )
            .expect_err("duplicate poller handle should error");

        match err {
            ServerErr::ShutdownMngrDuplicateArgErr(err) => {
                assert_eq!(err.arg_name, "poller_handle");
            }
            _ => panic!("expected ShutdownMngrDuplicateArgErr"),
        }
    }

    #[tokio::test]
    async fn register_handle_rejects_mqtt_duplicates() {
        let mut shutdown_manager = new_shutdown_manager();

        shutdown_manager
            .register_handle(
                |mgr| &mut mgr.mqtt_worker_handle,
                "mqtt_handle",
                spawn_immediate_handle(),
            )
            .unwrap();

        let err = shutdown_manager
            .register_handle(
                |mgr| &mut mgr.mqtt_worker_handle,
                "mqtt_handle",
                spawn_immediate_handle(),
            )
            .expect_err("duplicate mqtt handle should error");

        match err {
            ServerErr::ShutdownMngrDuplicateArgErr(err) => {
                assert_eq!(err.arg_name, "mqtt_handle");
            }
            _ => panic!("expected ShutdownMngrDuplicateArgErr"),
        }
    }

    #[tokio::test]
    async fn register_handle_rejects_scan_worker_duplicates() {
        let mut shutdown_manager = new_shutdown_manager();

        shutdown_manager
            .register_handle(
                |mgr| &mut mgr.scan_worker_handle,
                "scan_handle",
                spawn_immediate_handle(),
            )
            .unwrap();

        let err = shutdown_manager
            .register_handle(
                |mgr| &mut mgr.scan_worker_handle,
                "scan_handle",
                spawn_immediate_handle(),
            )
            .expect_err("duplicate scan handle should error");

        match err {
            ServerErr::ShutdownMngrDuplicateArgErr(err) => {
                assert_eq!(err.arg_name, "scan_handle");
            }
            _ => panic!("expected ShutdownMngrDuplicateArgErr"),
        }
    }

    #[tokio::test]
    async fn register_handle_rejects_scan_bridge_duplicates() {
        let mut shutdown_manager = new_shutdown_manager();

        shutdown_manager
            .register_handle(
                |mgr| &mut mgr.sync_scan_bridge_worker_handle,
                "sync_scan_bridge_handle",
                spawn_immediate_handle(),
            )
            .unwrap();

        let err = shutdown_manager
            .register_handle(
                |mgr| &mut mgr.sync_scan_bridge_worker_handle,
                "sync_scan_bridge_handle",
                spawn_immediate_handle(),
            )
            .expect_err("duplicate sync-scan bridge handle should error");

        match err {
            ServerErr::ShutdownMngrDuplicateArgErr(err) => {
                assert_eq!(err.arg_name, "sync_scan_bridge_handle");
            }
            _ => panic!("expected ShutdownMngrDuplicateArgErr"),
        }
    }

    #[tokio::test]
    async fn register_handle_rejects_delete_worker_duplicates() {
        let mut shutdown_manager = new_shutdown_manager();

        shutdown_manager
            .register_handle(
                |mgr| &mut mgr.delete_worker_handle,
                "delete_worker_handle",
                spawn_immediate_handle(),
            )
            .unwrap();

        let err = shutdown_manager
            .register_handle(
                |mgr| &mut mgr.delete_worker_handle,
                "delete_worker_handle",
                spawn_immediate_handle(),
            )
            .expect_err("duplicate delete worker handle should error");

        match err {
            ServerErr::ShutdownMngrDuplicateArgErr(err) => {
                assert_eq!(err.arg_name, "delete_worker_handle");
            }
            _ => panic!("expected ShutdownMngrDuplicateArgErr"),
        }
    }

    // ============================= shutdown_impl ============================= //
    #[tokio::test]
    async fn shutdown_impl_runs_state_shutdown_after_panic() {
        let mut mgr = new_shutdown_manager();
        register_core_handles(&mut mgr, spawn_panicking_handle());
        let (_tmp, state, state_handle) = init_app_state().await;
        mgr.with_app_state(state, state_handle).unwrap();

        let err = mgr
            .shutdown_impl()
            .await
            .expect_err("worker panic should surface");

        assert!(matches!(err, ServerErr::JoinHandleErr(_)));
        assert!(mgr.token_refresh_worker_handle.is_none());
        assert!(mgr.poller_worker_handle.is_none());
        assert!(mgr.mqtt_worker_handle.is_none());
        assert!(mgr.socket_server_handle.is_none());
        assert!(mgr.app_state.is_none());
    }

    #[tokio::test]
    async fn shutdown_impl_returns_first_error() {
        let mut mgr = new_shutdown_manager();
        mgr.register_handle(
            |mgr| &mut mgr.poller_worker_handle,
            "poller_handle",
            spawn_panicking_handle(),
        )
        .unwrap();
        mgr.register_handle(
            |mgr| &mut mgr.mqtt_worker_handle,
            "mqtt_handle",
            spawn_panicking_handle(),
        )
        .unwrap();
        mgr.with_socket_server_handle(tokio::spawn(async { Err(sentinel_err()) }))
            .unwrap();

        let err = mgr
            .shutdown_impl()
            .await
            .expect_err("poller panic should surface");

        assert!(
            matches!(err, ServerErr::JoinHandleErr(_)),
            "the poller's error should win over the socket server's: {err:?}"
        );
        assert!(mgr.socket_server_handle.is_none());
    }

    #[tokio::test]
    async fn shutdown_impl_returns_socket_server_inner_error() {
        let mut mgr = new_shutdown_manager();
        mgr.with_socket_server_handle(tokio::spawn(async { Err(sentinel_err()) }))
            .unwrap();

        let err = mgr
            .shutdown_impl()
            .await
            .expect_err("socket server error should surface");

        match err {
            ServerErr::ShutdownMngrDuplicateArgErr(err) => {
                assert_eq!(err.arg_name, "sentinel");
            }
            _ => panic!("expected ShutdownMngrDuplicateArgErr"),
        }
    }

    #[tokio::test]
    async fn shutdown_impl_maps_socket_server_join_error() {
        let mut mgr = new_shutdown_manager();
        mgr.with_socket_server_handle(tokio::spawn(async { panic!("boom") }))
            .unwrap();

        let err = mgr
            .shutdown_impl()
            .await
            .expect_err("socket server panic should surface");

        assert!(matches!(err, ServerErr::JoinHandleErr(_)));
        assert!(mgr.socket_server_handle.is_none());
    }

    #[tokio::test]
    async fn shutdown_impl_maps_tcp_server_join_error() {
        let mut mgr = new_shutdown_manager();
        mgr.with_tcp_server_handle(tokio::spawn(async { panic!("boom") }), missing_file())
            .unwrap();

        let err = mgr
            .shutdown_impl()
            .await
            .expect_err("tcp server panic should surface");

        assert!(matches!(err, ServerErr::JoinHandleErr(_)));
        assert!(mgr.tcp_server_handle.is_none());
    }

    #[tokio::test]
    async fn shutdown_impl_returns_tcp_server_error() {
        let mut mgr = new_shutdown_manager();
        mgr.with_tcp_server_handle(tokio::spawn(async { Err(sentinel_err()) }), missing_file())
            .unwrap();

        let err = mgr.shutdown_impl().await.expect_err("tcp server error");

        assert!(matches!(err, ServerErr::ShutdownMngrDuplicateArgErr(_)));
        assert!(mgr.tcp_server_handle.is_none());
    }

    #[tokio::test]
    async fn with_tcp_server_handle_rejects_duplicate() {
        let mut mgr = new_shutdown_manager();
        mgr.with_tcp_server_handle(tokio::spawn(async { Ok(()) }), missing_file())
            .unwrap();

        let err = mgr
            .with_tcp_server_handle(tokio::spawn(async { Ok(()) }), missing_file())
            .expect_err("second handle is rejected");

        assert!(matches!(err, ServerErr::ShutdownMngrDuplicateArgErr(_)));
    }

    // a discovery path that doesn't exist, so its removal is a no-op
    fn missing_file() -> filesys::File {
        filesys::File::new(
            std::env::temp_dir().join(format!("miru-missing-{}.json", uuid::Uuid::new_v4())),
        )
    }

    #[tokio::test]
    async fn shutdown_impl_removes_tcp_discovery_file() {
        let file = filesys::File::new(
            std::env::temp_dir().join(format!("miru-discovery-{}.json", uuid::Uuid::new_v4())),
        );
        files::write_string(&file, "{}", WriteOptions::default())
            .await
            .unwrap();
        let mut mgr = new_shutdown_manager();
        mgr.with_tcp_server_handle(tokio::spawn(async { Ok(()) }), file.clone())
            .unwrap();

        mgr.shutdown_impl().await.unwrap();

        assert!(!file.exists());
        assert!(mgr.tcp_discovery_file.is_none());
    }

    #[tokio::test]
    async fn shutdown_impl_logs_discovery_removal_failure() {
        let dir = filesys::Dir::new(
            std::env::temp_dir().join(format!("miru-discovery-{}", uuid::Uuid::new_v4())),
        );
        dirs::create(&dir).await.unwrap();
        let mut mgr = new_shutdown_manager();
        mgr.with_tcp_server_handle(
            tokio::spawn(async { Ok(()) }),
            filesys::File::new(dir.path()),
        )
        .unwrap();

        mgr.shutdown_impl().await.unwrap();

        assert!(dir.path().is_dir());
        dirs::delete(&dir).await.unwrap();
    }

    #[tokio::test]
    async fn shutdown_impl_maps_scan_worker_join_error() {
        let mut mgr = new_shutdown_manager();
        mgr.register_handle(
            |mgr| &mut mgr.scan_worker_handle,
            "scan_handle",
            spawn_panicking_handle(),
        )
        .unwrap();

        let err = mgr
            .shutdown_impl()
            .await
            .expect_err("scan worker panic should surface");

        assert!(matches!(err, ServerErr::JoinHandleErr(_)));
        assert!(mgr.scan_worker_handle.is_none());
    }

    #[tokio::test]
    async fn shutdown_impl_maps_scan_bridge_join_error() {
        let mut mgr = new_shutdown_manager();
        mgr.register_handle(
            |mgr| &mut mgr.sync_scan_bridge_worker_handle,
            "sync_scan_bridge_handle",
            spawn_panicking_handle(),
        )
        .unwrap();

        let err = mgr
            .shutdown_impl()
            .await
            .expect_err("sync-scan bridge worker panic should surface");

        assert!(matches!(err, ServerErr::JoinHandleErr(_)));
        assert!(mgr.sync_scan_bridge_worker_handle.is_none());
    }

    #[tokio::test]
    async fn shutdown_impl_ok_when_all_steps_succeed() {
        let mut mgr = new_shutdown_manager();
        register_core_handles(&mut mgr, spawn_immediate_handle());
        mgr.register_handle(
            |mgr| &mut mgr.scan_worker_handle,
            "scan_handle",
            spawn_immediate_handle(),
        )
        .unwrap();
        mgr.register_handle(
            |mgr| &mut mgr.sync_scan_bridge_worker_handle,
            "sync_scan_bridge_handle",
            spawn_immediate_handle(),
        )
        .unwrap();

        mgr.shutdown_impl().await.unwrap();

        assert!(mgr.token_refresh_worker_handle.is_none());
        assert!(mgr.poller_worker_handle.is_none());
        assert!(mgr.mqtt_worker_handle.is_none());
        assert!(mgr.socket_server_handle.is_none());
        assert!(mgr.scan_worker_handle.is_none());
        assert!(mgr.sync_scan_bridge_worker_handle.is_none());
    }

    fn register_core_handles(mgr: &mut ShutdownManager, token_refresh: JoinHandle<()>) {
        mgr.register_handle(
            |mgr| &mut mgr.token_refresh_worker_handle,
            "token_refresh_handle",
            token_refresh,
        )
        .unwrap();
        mgr.register_handle(
            |mgr| &mut mgr.poller_worker_handle,
            "poller_handle",
            spawn_immediate_handle(),
        )
        .unwrap();
        mgr.register_handle(
            |mgr| &mut mgr.mqtt_worker_handle,
            "mqtt_handle",
            spawn_immediate_handle(),
        )
        .unwrap();
        mgr.with_socket_server_handle(tokio::spawn(async { Ok(()) }))
            .unwrap();
    }

    async fn init_app_state() -> (
        test_dirs::TempDir,
        Arc<AppState>,
        Pin<Box<dyn Future<Output = ()> + Send>>,
    ) {
        let tmp = test_dirs::temp("shutdown_impl_tests").unwrap();
        let layout = Layout::new(tmp.to_dir());

        let opts = WriteOptions::default();
        files::write_string(&layout.auth().private_key(), "test", opts)
            .await
            .unwrap();
        files::write_string(&layout.auth().public_key(), "test", opts)
            .await
            .unwrap();
        files::write_json(&layout.device(), &Device::default(), opts)
            .await
            .unwrap();

        let (state, state_handle) = AppState::init(
            &layout,
            Capacities::default(),
            Arc::new(http::Client::new("doesntmatter").unwrap()),
            fsm::RetryPolicy::default(),
        )
        .await
        .unwrap();
        (tmp, Arc::new(state), Box::pin(state_handle))
    }

    fn sentinel_err() -> ServerErr {
        ServerErr::ShutdownMngrDuplicateArgErr(ShutdownMngrDuplicateArgErr {
            arg_name: "sentinel".to_string(),
            trace: trace!(),
        })
    }

    fn spawn_panicking_handle() -> tokio::task::JoinHandle<()> {
        tokio::spawn(async { panic!("boom") })
    }

    fn spawn_immediate_handle() -> tokio::task::JoinHandle<()> {
        tokio::spawn(async {})
    }

    fn new_shutdown_manager() -> ShutdownManager {
        let (shutdown_tx, _) = broadcast::channel(1);
        ShutdownManager::new(shutdown_tx, LifecycleOptions::default())
    }
}
