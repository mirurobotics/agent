// internal crates
use crate::app::shutdown_manager::*;
use crate::deploy::fsm;
use crate::disk::{Capacities, Layout};
use crate::filesys::{dirs, files, PathExt, WriteOptions};
use crate::http;
use crate::models::Device;
use crate::test_utils::filesys::{dirs as test_dirs, missing_file};

#[path = "shutdown_manager_errors_tests.rs"]
mod errors;

#[path = "shutdown_manager_register_tests.rs"]
mod register;

#[tokio::test]
async fn shutdown_impl_runs_state_shutdown_after_panic() {
    let mut mgr = new_shutdown_manager();
    register_core_handles(&mut mgr, spawn_panicking_handle());
    let fixture = init_app_state().await;
    mgr.with_app_state(fixture.state, fixture.workers).unwrap();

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
async fn with_tcp_server_handle_rejects_duplicate() {
    let mut mgr = new_shutdown_manager();
    mgr.with_tcp_server_handle(tokio::spawn(async { Ok(()) }), missing_file())
        .unwrap();

    let err = mgr
        .with_tcp_server_handle(tokio::spawn(async { Ok(()) }), missing_file())
        .expect_err("second handle is rejected");

    assert!(matches!(err, ServerErr::ShutdownMngrDuplicateArgErr(_)));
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

struct AppStateFixture {
    _tmp: test_dirs::TempDir,
    state: Arc<AppState>,
    workers: Pin<Box<dyn Future<Output = ()> + Send>>,
}

async fn init_app_state() -> AppStateFixture {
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

    let spawned = AppState::init(
        &layout,
        Capacities::default(),
        Arc::new(http::Client::new("doesntmatter").unwrap()),
        fsm::RetryPolicy::default(),
    )
    .await
    .unwrap();
    AppStateFixture {
        _tmp: tmp,
        state: Arc::new(spawned.state),
        workers: Box::pin(spawned.workers),
    }
}

fn new_shutdown_manager() -> ShutdownManager {
    let (shutdown_tx, _) = broadcast::channel(1);
    ShutdownManager::new(shutdown_tx, LifecycleOptions::default())
}

fn spawn_immediate_handle() -> tokio::task::JoinHandle<()> {
    tokio::spawn(async {})
}

fn spawn_panicking_handle() -> tokio::task::JoinHandle<()> {
    tokio::spawn(async { panic!("boom") })
}
