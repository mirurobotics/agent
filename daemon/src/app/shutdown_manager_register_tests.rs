// internal crates
use crate::app::shutdown_manager::tests::*;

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
