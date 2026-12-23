// internal crates
use crate::app::shutdown_manager::tests::*;
use crate::test_utils::filesys::missing_file;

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

fn sentinel_err() -> ServerErr {
    ServerErr::ShutdownMngrDuplicateArgErr(ShutdownMngrDuplicateArgErr {
        arg_name: "sentinel".to_string(),
        trace: trace!(),
    })
}
