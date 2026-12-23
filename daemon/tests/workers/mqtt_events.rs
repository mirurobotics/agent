// internal crates
use crate::mocks::{mqtt_client::MockClient, syncer::MockSyncer};
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::disk::{self, Layout};
use miru_daemon::models::{Device, DeviceStatus};
use miru_daemon::mqtt::device::{Ping, SyncDevice};
use miru_daemon::mqtt::errors::MockErr;
use miru_daemon::mqtt::{topics, MQTTError};
use miru_daemon::sync::errors::MockErr as SyncMockErr;
use miru_daemon::sync::syncer::{CooldownEnd, SyncEvent, SyncFailure};
use miru_daemon::sync::SyncErr;
use miru_daemon::workers::mqtt_events::{handle_event, handle_syncer_event};

// external crates
use chrono::Utc;
use rumqttc::{ConnAck, ConnectReturnCode, Event, Incoming, Publish, QoS};

pub mod handle_syncer_event {
    use super::*;

    #[tokio::test]
    async fn sync_success_publishes_device_sync() {
        let event = SyncEvent::SyncSuccess;
        let mqtt_client = MockClient::default();
        handle_syncer_event(&event, "device_id", &mqtt_client).await;
        assert_eq!(
            mqtt_client.num_publish_calls_to(&topics::device_sync("device_id")),
            1
        );
    }

    #[tokio::test]
    async fn ignored_syncer_events() {
        for event in [
            SyncEvent::SyncFailed(SyncFailure {
                is_network_conn_err: true,
            }),
            SyncEvent::CooldownEnd(CooldownEnd::SyncSuccess),
            SyncEvent::CooldownEnd(CooldownEnd::SyncFailure),
        ] {
            let mqtt_client = MockClient::default();
            handle_syncer_event(&event, "device_id", &mqtt_client).await;
            assert_eq!(
                mqtt_client.num_publish_calls_to(&topics::device_sync("device_id")),
                0
            );
        }
    }
}

pub mod handle_connection_events;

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
