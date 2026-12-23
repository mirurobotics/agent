// internal crates
use super::*;

#[tokio::test]
async fn unsuccessful_connack_event_is_ignored() {
    let dir = test_dirs::temp("testing").unwrap();
    let layout = Layout::new(dir.to_dir());

    let (device_file, _) = disk::Device::spawn_with_default(64, layout.device(), Device::default())
        .await
        .unwrap();

    let event = Event::Incoming(Incoming::ConnAck(ConnAck {
        code: ConnectReturnCode::RefusedProtocolVersion,
        session_present: false,
    }));
    let mqtt_client = MockClient::default();
    let syncer = MockSyncer::default();
    handle_event(&event, &mqtt_client, &syncer, "device_id", &device_file).await;

    assert_eq!(syncer.num_sync_calls(), 0);
    let device = device_file.read().await.unwrap();
    assert_eq!(device.status, DeviceStatus::Offline);
}

#[tokio::test]
async fn successful_connack_event() {
    let dir = test_dirs::temp("testing").unwrap();
    let layout = Layout::new(dir.to_dir());

    let (device_file, _) = disk::Device::spawn_with_default(
        64,
        layout.device(),
        Device {
            status: DeviceStatus::Offline,
            last_connected_at: Utc::now(),
            ..Device::default()
        },
    )
    .await
    .unwrap();

    let event = Event::Incoming(Incoming::ConnAck(ConnAck {
        code: ConnectReturnCode::Success,
        session_present: false,
    }));
    let mqtt_client = MockClient::default();
    let syncer = MockSyncer::default();
    let before_event = Utc::now();
    handle_event(&event, &mqtt_client, &syncer, "device_id", &device_file).await;

    let device = device_file.read().await.unwrap();
    assert_eq!(device.status, DeviceStatus::Online);
    assert!(device.last_connected_at >= before_event);
    assert!(device.last_connected_at <= Utc::now());
}

#[tokio::test]
async fn connack_success_resubscribes_to_sync_and_ping() {
    let dir = test_dirs::temp("testing").unwrap();
    let layout = Layout::new(dir.to_dir());

    let (device_file, _) = disk::Device::spawn_with_default(64, layout.device(), Device::default())
        .await
        .unwrap();

    let event = Event::Incoming(Incoming::ConnAck(ConnAck {
        code: ConnectReturnCode::Success,
        session_present: false,
    }));
    let mqtt_client = MockClient::default();
    let syncer = MockSyncer::default();
    handle_event(&event, &mqtt_client, &syncer, "device_id", &device_file).await;

    assert_eq!(
        mqtt_client.num_subscribe_calls_to(&topics::device_sync("device_id")),
        1
    );
    assert_eq!(
        mqtt_client.num_subscribe_calls_to(&topics::device_ping("device_id")),
        1
    );
}

#[tokio::test]
async fn connack_non_success_does_not_subscribe() {
    let dir = test_dirs::temp("testing").unwrap();
    let layout = Layout::new(dir.to_dir());

    let (device_file, _) = disk::Device::spawn_with_default(64, layout.device(), Device::default())
        .await
        .unwrap();

    let event = Event::Incoming(Incoming::ConnAck(ConnAck {
        code: ConnectReturnCode::BadUserNamePassword,
        session_present: false,
    }));
    let mqtt_client = MockClient::default();
    let syncer = MockSyncer::default();
    handle_event(&event, &mqtt_client, &syncer, "device_id", &device_file).await;

    assert_eq!(
        mqtt_client.num_subscribe_calls_to(&topics::device_sync("device_id")),
        0
    );
    assert_eq!(
        mqtt_client.num_subscribe_calls_to(&topics::device_ping("device_id")),
        0
    );
}

#[tokio::test]
async fn connack_subscribe_error_still_marks_connected() {
    let dir = test_dirs::temp("testing").unwrap();
    let layout = Layout::new(dir.to_dir());

    let (device_file, _) = disk::Device::spawn_with_default(64, layout.device(), Device::default())
        .await
        .unwrap();

    let event = Event::Incoming(Incoming::ConnAck(ConnAck {
        code: ConnectReturnCode::Success,
        session_present: false,
    }));
    let mqtt_client = MockClient {
        subscribe_fn: Box::new(|| {
            Err(Box::new(MQTTError::MockErr(MockErr {
                is_authentication_error: false,
                is_network_conn_err: false,
            })))
        }),
        ..Default::default()
    };
    let syncer = MockSyncer::default();
    handle_event(&event, &mqtt_client, &syncer, "device_id", &device_file).await;

    let device = device_file.read().await.unwrap();
    assert_eq!(device.status, DeviceStatus::Online);
}

#[tokio::test]
async fn disconnect_event() {
    let dir = test_dirs::temp("testing").unwrap();
    let layout = Layout::new(dir.to_dir());

    let (device_file, _) = disk::Device::spawn_with_default(
        64,
        layout.device(),
        Device {
            status: DeviceStatus::Online,
            last_disconnected_at: Utc::now(),
            ..Device::default()
        },
    )
    .await
    .unwrap();

    let event = Event::Incoming(Incoming::Disconnect);
    let mqtt_client = MockClient::default();
    let syncer = MockSyncer::default();
    let before_event = Utc::now();
    handle_event(&event, &mqtt_client, &syncer, "device_id", &device_file).await;

    let device = device_file.read().await.unwrap();
    assert_eq!(device.status, DeviceStatus::Offline);
    assert!(device.last_disconnected_at >= before_event);
    assert!(device.last_disconnected_at <= Utc::now());
}
