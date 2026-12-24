// internal crates
use super::*;

#[tokio::test]
async fn fail_missing_private_key_file() {
    let env = TestEnv::new();
    let result = env.init().await;
    match result {
        Err(ServerErr::FileSysErr(err)) => {
            assert!(matches!(err, FileSysErr::PathDoesNotExistErr(_)));
        }
        Err(err) => {
            panic!("Expected FileSysErr not {err:?}");
        }
        Ok(_) => {
            panic!("expected error from initializing server state");
        }
    }
}

#[tokio::test]
async fn fail_missing_public_key_file() {
    let env = TestEnv::new();
    env.write_private_key().await;
    let result = env.init().await;
    match result {
        Err(ServerErr::FileSysErr(err)) => {
            assert!(matches!(err, FileSysErr::PathDoesNotExistErr(_)));
        }
        Err(err) => {
            panic!("Expected FileSysErr not {err:?}");
        }
        Ok(_) => {
            panic!("expected error from initializing server state");
        }
    }
}

#[tokio::test]
async fn fail_missing_device_id() {
    let env = TestEnv::new();
    env.write_keys().await;
    let result = env.init().await;
    assert!(matches!(
        result,
        Err(ServerErr::DiskErr(DiskErr::ResolveDeviceIDErr(_)))
    ));
}

#[tokio::test]
async fn success_missing_device_file_but_valid_token() {
    let env = TestEnv::new();
    env.write_keys().await;

    let token_file = env.layout.auth().token();
    let token = Token {
            token: "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJpYXQiOjE3NDU2MzgzMTUsInN1YiI6ImNsaV8xMjMiLCJpc3MiOiJtaXJ1IiwiYXVkIjoiY2xpZW50IiwiZXhwIjoxNzIxNTE3MDM0fQ.4ARFzYZSF_i9PjPZRJtH7HcmE_vv5tuZIpKkniua6BY".to_string(),
            expires_at: Utc::now(),
        };
    files::write_json(&token_file, &token, WriteOptions::default())
        .await
        .unwrap();

    let _spawned = env.init().await.unwrap();

    let device_file = env.layout.device();
    let expected_device = Device {
        id: "cli_123".to_string(),
        activated: true,
        status: DeviceStatus::Offline,
        ..Device::default()
    };
    let device = files::read_json::<Device>(&device_file).await.unwrap();
    assert_eq!(
        device, expected_device,
        "the device id should come from the token's sub claim"
    );
}

#[tokio::test]
async fn success_missing_token_file() {
    let env = TestEnv::valid().await;

    let _spawned = env.init().await.unwrap();

    let token_file = env.layout.auth().token();
    let token = files::read_json::<Token>(&token_file).await.unwrap();
    assert_eq!(token.token, Token::default().token);
}

#[tokio::test]
async fn success_set_device_to_offline_on_boot() {
    let env = TestEnv::new();
    env.write_keys().await;
    let device = Device {
        id: "dvc_123".to_string(),
        activated: true,
        status: DeviceStatus::Online,
        ..Device::default()
    };
    env.write_device(&device).await;

    let _ = env.init().await.unwrap();

    let device_file = env.layout.device();
    let device = files::read_json::<Device>(&device_file).await.unwrap();
    assert_eq!(device.status, DeviceStatus::Offline);
}

#[tokio::test]
async fn scanner_spawned() {
    let env = TestEnv::valid().await;

    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    state.scanner.scan().await.unwrap();
    assert!(env.layout.scanner_snapshot().exists());

    state.shutdown().await.unwrap();
    workers.await;
}

#[tokio::test]
async fn scanner_degrades_when_snapshot_path_unwritable() {
    let env = TestEnv::valid().await;
    let blocking_dir = Dir::new(env.layout.scanner_snapshot().path().clone());
    dirs::create(&blocking_dir).await.unwrap();

    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    state.scanner.scan().await.unwrap();

    state.shutdown().await.unwrap();
    workers.await;

    assert!(
        blocking_dir.path().is_dir(),
        "the scanner should run without saving a snapshot over the blocking directory"
    );
}

#[tokio::test]
async fn uploader_spawned() {
    let env = TestEnv::valid().await;

    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    state.uploader.len().await.unwrap();

    state.shutdown().await.unwrap();
    workers.await;
}

#[tokio::test]
async fn deleter_spawned() {
    let env = TestEnv::valid().await;

    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    state.deleter.len().await.unwrap();
    assert!(env.layout.delete_queue().exists());

    state.shutdown().await.unwrap();
    workers.await;
}

#[tokio::test]
async fn deleter_degrades_when_snapshot_path_unwritable() {
    let env = TestEnv::valid().await;
    let blocking_dir = Dir::new(env.layout.delete_queue().path().clone());
    dirs::create(&blocking_dir).await.unwrap();

    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    state.deleter.len().await.unwrap();

    state.shutdown().await.unwrap();
    workers.await;

    assert!(
        blocking_dir.path().is_dir(),
        "the deleter should run without saving a snapshot over the blocking directory"
    );
}

#[tokio::test]
async fn cal_uploader_spawned() {
    let env = TestEnv::valid().await;

    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    state.cal_uploader.num_queued_uploads().await.unwrap();
    assert!(env.layout.calibrations().queue().exists());

    state.shutdown().await.unwrap();
    workers.await;
}

#[tokio::test]
async fn latest_cals_lists_what_cal_uploader_reports() {
    let env = TestEnv::valid().await;
    let SpawnedAppState { state, workers } = env.init().await.unwrap();
    let report = report("arm");

    state.cal_uploader.report(report.clone()).await.unwrap();
    let entries = state.latest_cals.list(&Filter::default()).await.unwrap();

    state.shutdown().await.unwrap();
    workers.await;
    assert_eq!(entries, [report.metadata]);
}

#[tokio::test]
async fn cal_uploader_degrades_when_queue_path_unwritable() {
    let env = TestEnv::valid().await;
    let queue = env.layout.calibrations().queue();
    let blocking_dir = Dir::new(queue.path().clone());
    dirs::create(&blocking_dir).await.unwrap();

    let SpawnedAppState { state, workers } = env.init().await.unwrap();

    state.cal_uploader.num_queued_uploads().await.unwrap();

    state.shutdown().await.unwrap();
    workers.await;

    assert!(
        blocking_dir.path().is_dir(),
        "the calibration uploader should run without saving a queue over the blocking directory"
    );
}
