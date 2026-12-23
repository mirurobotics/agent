// internal crates
use crate::mocks::{mqtt_client::MockClient, syncer::MockSyncer, token_manager::MockTokenManager};
use crate::test_utils::{filesys::dirs as test_dirs, mqtt as test_mqtt};
use miru_daemon::authn::Token;
use miru_daemon::disk::{self, Layout};
use miru_daemon::models::{Device, DeviceStatus};
use miru_daemon::mqtt::client::Client;
use miru_daemon::mqtt::device::{Ping, SyncDevice};
use miru_daemon::mqtt::errors::MockErr;
use miru_daemon::mqtt::{topics, MQTTError};
use miru_daemon::sync::errors::MockErr as SyncMockErr;
use miru_daemon::sync::SyncErr;
use miru_daemon::workers::mqtt::{self, handle_error};
use miru_daemon::workers::mqtt_events::handle_event;

// external crates
use chrono::Utc;
use rumqttc::{Event, Incoming, Publish, QoS};

pub mod handle_sync_events {
    use super::*;

    #[tokio::test]
    async fn sync_request_unserializable() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());

        let device = Device::default();
        let (device_file, _) =
            disk::Device::spawn_with_default(64, layout.device(), device.clone())
                .await
                .unwrap();

        let event = Event::Incoming(Incoming::Publish(Publish::new(
            topics::device_sync(&device.id),
            QoS::AtLeastOnce,
            "invalid".to_string(),
        )));
        let mqtt_client = MockClient::default();
        let syncer = MockSyncer::default();
        handle_event(&event, &mqtt_client, &syncer, &device.id, &device_file).await;

        assert_eq!(syncer.num_sync_calls(), 1);
    }

    #[tokio::test]
    async fn sync_request_is_synced() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());

        let device = Device::default();
        let (device_file, _) =
            disk::Device::spawn_with_default(64, layout.device(), device.clone())
                .await
                .unwrap();

        let payload = SyncDevice { is_synced: true };
        let payload_bytes = serde_json::to_vec(&payload).unwrap();
        let event = Event::Incoming(Incoming::Publish(Publish::new(
            topics::device_sync(&device.id),
            QoS::AtLeastOnce,
            payload_bytes,
        )));
        let mqtt_client = MockClient::default();
        let syncer = MockSyncer::default();
        handle_event(&event, &mqtt_client, &syncer, &device.id, &device_file).await;

        assert_eq!(syncer.num_sync_calls(), 0);
    }

    #[tokio::test]
    async fn sync_request_is_not_synced() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());

        let device = Device::default();
        let (device_file, _) =
            disk::Device::spawn_with_default(64, layout.device(), device.clone())
                .await
                .unwrap();

        let payload = SyncDevice { is_synced: false };
        let payload_bytes = serde_json::to_vec(&payload).unwrap();
        let event = Event::Incoming(Incoming::Publish(Publish::new(
            topics::device_sync(&device.id),
            QoS::AtLeastOnce,
            payload_bytes,
        )));
        let mqtt_client = MockClient::default();
        let syncer = MockSyncer::default();
        handle_event(&event, &mqtt_client, &syncer, &device.id, &device_file).await;

        assert_eq!(syncer.num_sync_calls(), 1);
    }

    #[tokio::test]
    async fn sync_error() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());

        let device = Device::default();
        let (device_file, _) =
            disk::Device::spawn_with_default(64, layout.device(), device.clone())
                .await
                .unwrap();

        let payload = SyncDevice { is_synced: false };
        let payload_bytes = serde_json::to_vec(&payload).unwrap();
        let event = Event::Incoming(Incoming::Publish(Publish::new(
            topics::device_sync(&device.id),
            QoS::AtLeastOnce,
            payload_bytes,
        )));
        let mqtt_client = MockClient::default();
        let syncer = MockSyncer::default();
        syncer.set_sync(|| {
            Err(SyncErr::MockErr(SyncMockErr {
                is_network_conn_err: false,
            }))
        });
        handle_event(&event, &mqtt_client, &syncer, &device.id, &device_file).await;

        assert_eq!(syncer.num_sync_calls(), 1);
    }
}

pub mod handle_ping_events {
    use super::*;

    #[tokio::test]
    async fn ping_request_unserializable() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());

        let device = Device::default();
        let (device_file, _) =
            disk::Device::spawn_with_default(64, layout.device(), device.clone())
                .await
                .unwrap();

        let event = Event::Incoming(Incoming::Publish(Publish::new(
            topics::device_ping(&device.id),
            QoS::AtLeastOnce,
            "invalid".to_string(),
        )));
        let mqtt_client = MockClient::default();
        let syncer = MockSyncer::default();
        handle_event(&event, &mqtt_client, &syncer, &device.id, &device_file).await;

        assert_eq!(
            mqtt_client.num_publish_calls_to(&topics::device_pong(&device.id)),
            0
        );
    }

    #[tokio::test]
    async fn pong_success() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());

        let device = Device::default();
        let (device_file, _) =
            disk::Device::spawn_with_default(64, layout.device(), device.clone())
                .await
                .unwrap();

        let payload = Ping {
            message_id: "123e4567-e89b-12d3-a456-426614174000".to_string(),
            timestamp: Utc::now().to_rfc3339(),
        };
        let payload_bytes = serde_json::to_vec(&payload).unwrap();
        let event = Event::Incoming(Incoming::Publish(Publish::new(
            topics::device_ping(&device.id),
            QoS::AtLeastOnce,
            payload_bytes,
        )));
        let mqtt_client = MockClient::default();
        let syncer = MockSyncer::default();
        handle_event(&event, &mqtt_client, &syncer, &device.id, &device_file).await;

        assert_eq!(
            mqtt_client.num_publish_calls_to(&topics::device_pong(&device.id)),
            1
        );
    }
}

pub mod handle_mqtt_error {
    use super::*;

    struct Fixture {
        device: Device,
        device_file: disk::Device,
        token_mngr: MockTokenManager,
        _dir: test_dirs::TempDir,
    }

    impl Fixture {
        async fn new(status: DeviceStatus) -> Self {
            let dir = test_dirs::temp("testing").unwrap();
            let layout = Layout::new(dir.to_dir());

            let device = Device {
                id: "device_id".to_string(),
                session_id: "device_session_id".to_string(),
                status,
                ..Device::default()
            };
            let (device_file, _) =
                disk::Device::spawn_with_default(64, layout.device(), device.clone())
                    .await
                    .unwrap();

            let token = Token {
                token: "token".to_string(),
                expires_at: Utc::now(),
            };
            Self {
                device,
                device_file,
                token_mngr: MockTokenManager::new(token),
                _dir: dir,
            }
        }
    }

    #[tokio::test]
    async fn authentication_error_triggers_token_refresh() {
        let fixture = Fixture::new(DeviceStatus::Offline).await;
        let error = MQTTError::MockErr(MockErr {
            is_authentication_error: true,
            is_network_conn_err: false,
        });

        let options = test_mqtt::options();
        let (client, eventloop) = Client::new(&options);
        let created_at = client.created_at;

        let before_patch = Utc::now();
        let state = mqtt::State {
            client,
            eventloop,
            err_streak: 2,
        };
        let state = handle_error(
            state,
            error,
            &fixture.device,
            &fixture.token_mngr,
            &options.connect_address,
            &fixture.device_file,
        )
        .await;
        assert_eq!(fixture.token_mngr.num_refresh_token_calls(), 1);

        assert_eq!(state.err_streak, 3);

        assert_ne!(state.client.created_at, created_at);

        let device = fixture.device_file.read().await.unwrap();
        assert_eq!(device.status, DeviceStatus::Offline);
        assert!(
            device.last_disconnected_at <= before_patch,
            "a device that was already offline should keep its disconnect time"
        );
    }

    #[tokio::test]
    async fn generic_error_increments_streak_and_sets_offline() {
        let fixture = Fixture::new(DeviceStatus::Online).await;
        let error = MQTTError::MockErr(MockErr {
            is_authentication_error: false,
            is_network_conn_err: false,
        });

        let options = test_mqtt::options();
        let (client, eventloop) = Client::new(&options);
        let created_at = client.created_at;

        let before_patch = Utc::now();
        let state = mqtt::State {
            client,
            eventloop,
            err_streak: 5,
        };
        let state = handle_error(
            state,
            error,
            &fixture.device,
            &fixture.token_mngr,
            &options.connect_address,
            &fixture.device_file,
        )
        .await;

        assert_eq!(fixture.token_mngr.num_refresh_token_calls(), 0);

        assert_eq!(state.err_streak, 6);

        assert_eq!(state.client.created_at, created_at);

        let device = fixture.device_file.read().await.unwrap();
        assert_eq!(device.status, DeviceStatus::Offline);
        assert!(device.last_disconnected_at >= before_patch);
        assert!(device.last_disconnected_at <= Utc::now());
    }

    #[tokio::test]
    async fn other_errors_are_ignored() {
        let fixture = Fixture::new(DeviceStatus::Online).await;
        let error = MQTTError::MockErr(MockErr {
            is_authentication_error: false,
            is_network_conn_err: true,
        });

        let options = test_mqtt::options();
        let (client, eventloop) = Client::new(&options);
        let created_at = client.created_at;

        let before_patch = Utc::now();
        let state = mqtt::State {
            client,
            eventloop,
            err_streak: 1,
        };
        let state = handle_error(
            state,
            error,
            &fixture.device,
            &fixture.token_mngr,
            &options.connect_address,
            &fixture.device_file,
        )
        .await;
        assert_eq!(fixture.token_mngr.num_refresh_token_calls(), 0);

        assert_eq!(state.err_streak, 1);

        assert_eq!(state.client.created_at, created_at);

        let device = fixture.device_file.read().await.unwrap();
        assert_eq!(device.status, DeviceStatus::Offline);
        assert!(device.last_disconnected_at >= before_patch);
        assert!(device.last_disconnected_at <= Utc::now());
    }
}
