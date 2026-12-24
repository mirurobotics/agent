// internal crates
use super::*;

// external crates
use tokio::time::Duration;

// Outer wall-clock net around join handles in each test. Purely hang
// protection -- its value is NOT part of the verified behavior. It
// must absorb coverage-instrumented, loaded-machine runs, so keep it
// generous; on success it never elapses and costs nothing.
const HANG_GUARD: Duration = Duration::from_secs(60);

#[tokio::test]
async fn success_device_offline() {
    let env = TestEnv::valid().await;

    let SpawnedAppState { state, workers } = env.init().await.unwrap();
    state.shutdown().await.unwrap();
    workers.await;
}

#[tokio::test]
async fn success_device_online() {
    let env = TestEnv::valid().await;

    let before_shutdown = Utc::now();
    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    set_device_online(&state).await;

    state.shutdown().await.unwrap();
    workers.await;

    let device_file = env.layout.device();
    let device = files::read_json::<Device>(&device_file).await.unwrap();
    assert_eq!(device.status, DeviceStatus::Offline);
    assert!(device.last_disconnected_at >= before_shutdown);
    assert!(device.last_disconnected_at <= Utc::now());
}

#[tokio::test]
async fn scanner_shutdown_error_does_not_abort_teardown() {
    let env = TestEnv::valid().await;
    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    set_device_online(&state).await;

    state.scanner.shutdown().await.unwrap();

    let err = state.shutdown().await.expect_err("scanner error surfaces");
    assert!(matches!(err, ServerErr::ScanErr(_)));
    workers.await;

    env.assert_storage_shut_down().await;
}

#[tokio::test]
async fn cal_uploader_shutdown_err_does_not_abort_teardown() {
    let env = TestEnv::valid().await;
    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    set_device_online(&state).await;

    state.cal_uploader.shutdown().await.unwrap();

    let err = state
        .shutdown()
        .await
        .expect_err("calibration uploader error surfaces");
    assert!(matches!(err, ServerErr::CalibrationsErr(_)));
    workers.await;

    env.assert_storage_shut_down().await;
}

#[tokio::test]
async fn latest_cals_shutdown_error_does_not_abort_teardown() {
    let env = TestEnv::valid().await;
    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    set_device_online(&state).await;

    state.latest_cals.shutdown().await.unwrap();

    let err = state
        .shutdown()
        .await
        .expect_err("latest store error surfaces");
    assert!(matches!(err, ServerErr::CalibrationsErr(_)));
    workers.await;

    env.assert_storage_shut_down().await;
}

#[tokio::test]
async fn uploader_shutdown_error_does_not_abort_teardown() {
    let env = TestEnv::valid().await;
    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    set_device_online(&state).await;

    state.uploader.shutdown().await.unwrap();

    let err = state.shutdown().await.expect_err("uploader error surfaces");
    assert!(matches!(err, ServerErr::UploadErr(_)));
    workers.await;

    env.assert_storage_shut_down().await;
}

#[tokio::test]
async fn syncer_shutdown_error_does_not_abort_teardown() {
    let env = TestEnv::valid().await;
    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    set_device_online(&state).await;

    state.syncer.shutdown().await.unwrap();

    let err = state.shutdown().await.expect_err("syncer error surfaces");
    assert!(matches!(err, ServerErr::SyncErr(_)));
    workers.await;

    env.assert_storage_shut_down().await;
}

#[tokio::test]
async fn event_hub_shutdown_error_does_not_abort_teardown() {
    let env = TestEnv::valid().await;
    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    set_device_online(&state).await;

    state.event_hub.shutdown().await.unwrap();

    let err = state
        .shutdown()
        .await
        .expect_err("event hub error surfaces");
    assert!(matches!(err, ServerErr::EventsErr(_)));
    workers.await;

    env.assert_storage_shut_down().await;
}

#[tokio::test]
async fn storage_shutdown_error_does_not_abort_teardown() {
    let env = TestEnv::valid().await;
    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    state.storage.shutdown().await.unwrap();

    let err = state.shutdown().await.expect_err("storage error surfaces");
    assert!(matches!(err, ServerErr::DiskErr(_)));
    workers.await;
}

#[tokio::test]
async fn token_mngr_shutdown_error_is_surfaced() {
    let env = TestEnv::valid().await;
    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    set_device_online(&state).await;

    state.token_mngr.shutdown().await.unwrap();

    let err = state
        .shutdown()
        .await
        .expect_err("token manager error surfaces");
    assert!(matches!(err, ServerErr::AuthnErr(_)));
    workers.await;

    env.assert_storage_shut_down().await;
}

#[tokio::test]
async fn success_with_scanner_enabled() {
    let env = TestEnv::valid().await;

    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    state.shutdown().await.unwrap();
    tokio::time::timeout(HANG_GUARD, workers)
        .await
        .expect("every actor task, including the scanner's, should join after shutdown");
}

#[tokio::test]
async fn returns_first_error_with_multiple_failures() {
    let env = TestEnv::valid().await;
    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    state.syncer.shutdown().await.unwrap();
    state.token_mngr.shutdown().await.unwrap();

    let err = state.shutdown().await.unwrap_err();
    assert!(
        matches!(err, ServerErr::SyncErr(_)),
        "the syncer shuts down before the token manager, so its error should be returned"
    );

    tokio::time::timeout(HANG_GUARD, workers).await.unwrap();
}

#[tokio::test]
async fn continues_past_storage_substore_failure() {
    let env = TestEnv::valid().await;
    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    state.storage.git_commits.shutdown().await.unwrap();

    let err = state.shutdown().await.unwrap_err();
    assert!(matches!(err, ServerErr::DiskErr(_)));

    tokio::time::timeout(HANG_GUARD, workers)
        .await
        .expect("the other stores and the token manager should still shut down");
}
