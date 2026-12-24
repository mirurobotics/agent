// standard crates
use std::future::pending;

// internal crates
use super::*;

// external crates
use tokio::sync::oneshot;

#[tokio::test]
async fn stops_during_retry_wait_without_changing_state() {
    let TempLayout { layout, _tmp } = prepare_layout("upgrade_stop_retry").await;
    seed_upgrade_state(&layout).await;
    let state_before = read_upgrade_state(&layout).await;
    let keys_before = read_keys(&layout).await;
    let mock = make_mock_client(backend_device("dvc_new", "new"));
    mock.set_get_device(|| Err(network_err()));

    let outcome = stop_during_retry_wait(&layout, &mock).await;

    assert_eq!(outcome.unwrap(), Reconcile::Stopped);
    assert_eq!(1, mock.call_count(Call::IssueDeviceToken));
    assert_eq!(1, mock.num_get_device_calls());
    assert_eq!(0, mock.num_update_device_calls());
    assert_eq!(state_before, read_upgrade_state(&layout).await);
    assert_eq!(keys_before, read_keys(&layout).await);
}

async fn stop_during_retry_wait(
    layout: &Layout,
    mock: &MockClient,
) -> Result<Reconcile, UpgradeErr> {
    let latch = Latch::new();
    let (entered_tx, entered_rx) = oneshot::channel();
    let entered_tx = Mutex::new(Some(entered_tx));
    let sleep_fn = |_| {
        let entered_tx = entered_tx.lock().unwrap().take().unwrap();
        async move {
            entered_tx.send(()).unwrap();
            pending::<()>().await;
        }
    };
    let attempt = reconcile(layout, mock, "v1.0.0", sleep_fn, &latch);
    let request_stop = async {
        entered_rx.await.unwrap();
        latch.trigger();
    };
    let (outcome, ()) = tokio::time::timeout(StdDuration::from_secs(5), async {
        tokio::join!(attempt, request_stop)
    })
    .await
    .expect("shutdown should interrupt the retry wait");

    outcome
}

#[tokio::test]
async fn already_requested_stop_skips_reconciliation() {
    let TempLayout { layout, _tmp } = prepare_layout("upgrade_stop_before_attempt").await;
    seed_upgrade_state(&layout).await;
    let state_before = read_upgrade_state(&layout).await;
    let keys_before = read_keys(&layout).await;
    let mock = make_mock_client(backend_device("dvc_new", "new"));
    let latch = Latch::new();
    latch.trigger();

    let outcome = reconcile(&layout, mock.as_ref(), "v1.0.0", no_sleep, &latch)
        .await
        .unwrap();

    assert_eq!(outcome, Reconcile::Stopped);
    assert!(mock.requests().is_empty());
    assert_eq!(state_before, read_upgrade_state(&layout).await);
    assert_eq!(keys_before, read_keys(&layout).await);
}

async fn read_upgrade_state(layout: &Layout) -> Vec<String> {
    let mut state = Vec::new();
    for file in [
        layout.agent_version(),
        layout.device(),
        layout.settings(),
        layout.auth().token(),
        layout.resources().file("stale.json"),
        layout.events_log_file(),
    ] {
        state.push(files::read_string(&file).await.unwrap());
    }
    state
}

#[tokio::test]
async fn stop_during_attempt_waits_for_reset_and_update() {
    let TempLayout { layout, _tmp } = prepare_layout("upgrade_stop_during_attempt").await;
    seed_upgrade_state(&layout).await;
    let keys_before = read_keys(&layout).await;
    let settings_before = files::read_json::<Settings>(&layout.settings())
        .await
        .unwrap();
    let backend_device = backend_device("dvc_new", "new");
    let expected_device = Device::from(&backend_device);
    let mock = make_mock_client(backend_device.clone());
    let latch = Latch::new();
    let latch_on_get = latch.clone();
    mock.set_get_device(move || {
        latch_on_get.trigger();
        Ok(backend_device.clone())
    });

    let outcome = tokio::time::timeout(
        StdDuration::from_secs(5),
        reconcile(&layout, mock.as_ref(), "v1.0.0", no_sleep, &latch),
    )
    .await
    .expect("shutdown should finish after the active attempt")
    .unwrap();

    assert_eq!(outcome, Reconcile::Stopped);
    assert_eq!(1, mock.call_count(Call::IssueDeviceToken));
    assert_eq!(1, mock.num_get_device_calls());
    assert_eq!(1, mock.num_update_device_calls());
    assert_disk_reset(&layout, "v1.0.0", &expected_device, &settings_before).await;
    assert_eq!(keys_before, read_keys(&layout).await);
}

async fn seed_upgrade_state(layout: &Layout) {
    let device = Device::from(&backend_device("dvc_old", "old"));
    let settings = Settings {
        enable_poller: false,
        ..Settings::default()
    };
    disk::setup::reset(layout, &device, &settings, "v0.0.1")
        .await
        .unwrap();
    dirs::create(&layout.resources()).await.unwrap();
    test_files::seed(&layout.resources().file("stale.json"), "old resource").await;
    test_files::seed(&layout.events_log_file(), "old event").await;
    test_files::seed(
        &layout.auth().token(),
        r#"{"token":"old.jwt.token","expires_at":"2026-01-01T00:00:00Z"}"#,
    )
    .await;
}

async fn assert_disk_reset(layout: &Layout, version: &str, device: &Device, settings: &Settings) {
    let actual_version = disk::agent_version::read(&layout.agent_version())
        .await
        .unwrap();
    assert_eq!(Some(version.to_string()), actual_version);
    let actual_device = files::read_json::<Device>(&layout.device()).await.unwrap();
    assert_eq!(device, &actual_device);
    let actual_settings = files::read_json::<Settings>(&layout.settings())
        .await
        .unwrap();
    assert_eq!(settings, &actual_settings);
    assert!(!layout.resources().exists());
    assert!(layout.events_dir().exists());
    assert!(!layout.events_log_file().exists());
}

#[tokio::test]
async fn missing_key_is_validation_error_with_pending_stop() {
    let TempLayout { layout, _tmp } = prepare_layout("upgrade_missing_key").await;
    files::delete(&layout.auth().private_key()).await.unwrap();
    let mock = make_mock_client(backend_device("dvc_new", "new"));
    let latch = Latch::new();
    latch.trigger();

    let result = reconcile(&layout, mock.as_ref(), "v1.0.0", no_sleep, &latch).await;

    assert!(matches!(
        result,
        Err(UpgradeErr::FileSysErr(FileSysErr::PathDoesNotExistErr(_)))
    ));
    assert!(mock.requests().is_empty());
}
