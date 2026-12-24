// internal crates
use super::*;

#[tokio::test]
async fn happy_path_writes_marker_and_updates_backend() {
    let TempLayout { layout, _tmp } = prepare_layout("reconcile_impl_happy").await;
    let mock = make_mock_client(backend_device("dvc_ri1", "happy"));

    let version = "v3.4.5";
    reconcile_impl(mock.as_ref(), &layout, version)
        .await
        .unwrap();

    let marker = disk::agent_version::read(&layout.agent_version())
        .await
        .unwrap();
    assert_eq!(marker, Some(version.to_string()));
    assert_eq!(mock.num_update_device_calls(), 1);
    assert!(mock.num_get_device_calls() >= 1);
    assert!(mock.call_count(Call::IssueDeviceToken) >= 1);
}

#[tokio::test]
async fn returns_authn_err_when_private_key_missing() {
    let TempLayout { layout, _tmp } = prepare_layout("reconcile_impl_no_pk").await;
    files::delete(&layout.auth().private_key()).await.unwrap();

    let mock = make_mock_client(backend_device("dvc_ri2", "no_pk"));
    let err = reconcile_impl(mock.as_ref(), &layout, "v1.0.0")
        .await
        .expect_err("expected AuthnErr from missing private key");
    match err {
        UpgradeErr::AuthnErr(_) => {}
        other => panic!("expected UpgradeErr::AuthnErr, got {other:?}"),
    }
}

#[tokio::test]
async fn returns_http_err_when_get_device_fails() {
    let TempLayout { layout, _tmp } = prepare_layout("reconcile_impl_get_fail").await;
    let mock = make_mock_client(backend_device("dvc_ri3", "get_fail"));
    mock.set_get_device(|| Err(network_err()));

    let err = reconcile_impl(mock.as_ref(), &layout, "v1.0.0")
        .await
        .expect_err("expected HTTPErr from get_device failure");
    match err {
        UpgradeErr::HTTPErr(_) => {}
        other => panic!("expected UpgradeErr::HTTPErr, got {other:?}"),
    }
}

#[tokio::test]
async fn returns_storage_err_when_reset_fails() {
    let TempLayout { layout, _tmp } = prepare_layout("reconcile_impl_reset_fail").await;
    test_files::block_with_dir(&layout.device()).await;

    let mock = make_mock_client(backend_device("dvc_ri4", "reset_fail"));
    let err = reconcile_impl(mock.as_ref(), &layout, "v1.0.0")
        .await
        .expect_err("expected DiskErr from reset failure");
    match err {
        UpgradeErr::DiskErr(_) => {}
        other => panic!("expected UpgradeErr::DiskErr, got {other:?}"),
    }
}

#[tokio::test]
async fn returns_http_err_when_update_device_fails() {
    let TempLayout { layout, _tmp } = prepare_layout("reconcile_impl_update_fail").await;
    let mock = make_mock_client(backend_device("dvc_ri5", "update_fail"));
    mock.set_update_device(|| Err(network_err()));

    let version = "v7.8.9";
    let err = reconcile_impl(mock.as_ref(), &layout, version)
        .await
        .expect_err("expected HTTPErr from update_device failure");
    match err {
        UpgradeErr::HTTPErr(_) => {}
        other => panic!("expected UpgradeErr::HTTPErr, got {other:?}"),
    }

    let marker = disk::agent_version::read(&layout.agent_version())
        .await
        .unwrap();
    assert_eq!(
        marker,
        Some(version.to_string()),
        "the marker should be written before update_device runs"
    );
}

#[tokio::test]
async fn preserves_customized_settings() {
    let TempLayout { layout, _tmp } = prepare_layout("reconcile_impl_preserves_settings").await;

    let staging = Settings {
        backend: Backend {
            host: BackendHost::new("staging.api.mirurobotics.com").unwrap(),
        },
        mqtt_broker: MQTTBroker {
            host: MqttHost::new("staging.mqtt.mirurobotics.com").unwrap(),
        },
        ..Settings::default()
    };
    files::write_json(&layout.settings(), &staging, WriteOptions::OVERWRITE_ATOMIC)
        .await
        .unwrap();

    let mock = make_mock_client(backend_device("dvc_ps1", "preserves"));
    reconcile_impl(mock.as_ref(), &layout, "v1.0.0")
        .await
        .unwrap();

    let on_disk = files::read_json::<Settings>(&layout.settings())
        .await
        .unwrap();
    assert_eq!(
        on_disk.backend.host.as_str(),
        "staging.api.mirurobotics.com"
    );
    assert_eq!(
        on_disk.mqtt_broker.host.as_str(),
        "staging.mqtt.mirurobotics.com"
    );
}

#[tokio::test]
async fn falls_back_to_defaults_when_settings_missing() {
    let TempLayout { layout, _tmp } = prepare_layout("reconcile_impl_settings_missing").await;

    let mock = make_mock_client(backend_device("dvc_sm1", "missing"));
    reconcile_impl(mock.as_ref(), &layout, "v1.0.0")
        .await
        .unwrap();

    let on_disk = files::read_json::<Settings>(&layout.settings())
        .await
        .unwrap();
    assert_eq!(on_disk, Settings::default());
}

#[tokio::test]
async fn falls_back_to_defaults_when_settings_corrupt() {
    let TempLayout { layout, _tmp } = prepare_layout("reconcile_impl_settings_corrupt").await;

    test_files::seed(&layout.settings(), "not-json").await;

    let mock = make_mock_client(backend_device("dvc_sc1", "corrupt"));
    reconcile_impl(mock.as_ref(), &layout, "v1.0.0")
        .await
        .unwrap();

    let on_disk = files::read_json::<Settings>(&layout.settings())
        .await
        .unwrap();
    assert_eq!(on_disk, Settings::default());
}
