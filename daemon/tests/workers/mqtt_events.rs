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

struct Fixture {
    device_file: disk::Device,
    mqtt_client: MockClient,
    syncer: MockSyncer,
    _dir: test_dirs::TempDir,
}

impl Fixture {
    async fn new(device: Device) -> Self {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let device_file = disk::Device::spawn_with_default(64, layout.device(), device)
            .await
            .unwrap()
            .handle;
        Self {
            device_file,
            mqtt_client: MockClient::default(),
            syncer: MockSyncer::default(),
            _dir: dir,
        }
    }

    async fn handle(&self, event: &Event) {
        handle_event(
            event,
            &self.mqtt_client,
            &self.syncer,
            "device_id",
            &self.device_file,
        )
        .await;
    }
}

fn connack(code: ConnectReturnCode) -> Event {
    Event::Incoming(Incoming::ConnAck(ConnAck {
        code,
        session_present: false,
    }))
}

fn publish(topic: String, payload: impl Into<Vec<u8>>) -> Event {
    Event::Incoming(Incoming::Publish(Publish::new(
        topic,
        QoS::AtLeastOnce,
        payload,
    )))
}

fn mqtt_err() -> Result<(), Box<MQTTError>> {
    Err(Box::new(MQTTError::MockErr(MockErr {
        is_authentication_error: false,
        is_network_conn_err: false,
    })))
}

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
    async fn a_failed_publish_is_not_retried() {
        let mqtt_client = MockClient {
            publish_fn: Box::new(mqtt_err),
            ..MockClient::default()
        };
        handle_syncer_event(&SyncEvent::SyncSuccess, "device_id", &mqtt_client).await;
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

pub mod handle_connection_events {
    use super::*;

    #[tokio::test]
    async fn unsuccessful_connack_event_is_ignored() {
        let fixture = Fixture::new(Device {
            status: DeviceStatus::Offline,
            ..Device::default()
        })
        .await;

        fixture
            .handle(&connack(ConnectReturnCode::RefusedProtocolVersion))
            .await;

        assert_eq!(fixture.syncer.num_sync_calls(), 0);
        let device = fixture.device_file.read().await.unwrap();
        assert_eq!(device.status, DeviceStatus::Offline);
    }

    #[tokio::test]
    async fn successful_connack_event() {
        let fixture = Fixture::new(Device {
            status: DeviceStatus::Offline,
            last_connected_at: Utc::now(),
            ..Device::default()
        })
        .await;

        let before_event = Utc::now();
        fixture.handle(&connack(ConnectReturnCode::Success)).await;

        let device = fixture.device_file.read().await.unwrap();
        assert_eq!(device.status, DeviceStatus::Online);
        assert!(device.last_connected_at >= before_event);
        assert!(device.last_connected_at <= Utc::now());
    }

    #[tokio::test]
    async fn connack_success_resubscribes_to_sync_and_ping() {
        let fixture = Fixture::new(Device::default()).await;

        fixture.handle(&connack(ConnectReturnCode::Success)).await;

        let client = &fixture.mqtt_client;
        let sync_topic = topics::device_sync("device_id");
        let ping_topic = topics::device_ping("device_id");
        assert_eq!(client.num_subscribe_calls_to(&sync_topic), 1);
        assert_eq!(client.num_subscribe_calls_to(&ping_topic), 1);
    }

    #[tokio::test]
    async fn connack_non_success_does_not_subscribe() {
        let fixture = Fixture::new(Device::default()).await;

        fixture
            .handle(&connack(ConnectReturnCode::BadUserNamePassword))
            .await;

        let client = &fixture.mqtt_client;
        let sync_topic = topics::device_sync("device_id");
        let ping_topic = topics::device_ping("device_id");
        assert_eq!(client.num_subscribe_calls_to(&sync_topic), 0);
        assert_eq!(client.num_subscribe_calls_to(&ping_topic), 0);
    }

    #[tokio::test]
    async fn connack_subscribe_error_still_marks_connected() {
        let mut fixture = Fixture::new(Device::default()).await;
        fixture.mqtt_client.subscribe_fn = Box::new(mqtt_err);

        fixture.handle(&connack(ConnectReturnCode::Success)).await;

        let device = fixture.device_file.read().await.unwrap();
        assert_eq!(device.status, DeviceStatus::Online);
    }

    #[tokio::test]
    async fn disconnect_event() {
        let fixture = Fixture::new(Device {
            status: DeviceStatus::Online,
            last_disconnected_at: Utc::now(),
            ..Device::default()
        })
        .await;

        let before_event = Utc::now();
        fixture.handle(&Event::Incoming(Incoming::Disconnect)).await;

        let device = fixture.device_file.read().await.unwrap();
        assert_eq!(device.status, DeviceStatus::Offline);
        assert!(device.last_disconnected_at >= before_event);
        assert!(device.last_disconnected_at <= Utc::now());
    }
}

pub mod handle_unknown_topics {
    use super::*;

    #[tokio::test]
    async fn neither_syncs_nor_publishes() {
        let fixture = Fixture::new(Device::default()).await;
        let ping = Ping {
            message_id: "message-1".to_string(),
            timestamp: Utc::now().to_rfc3339(),
        };
        let payload = serde_json::to_vec(&ping).unwrap();

        fixture
            .handle(&publish(topics::device_ping("other_device"), payload))
            .await;

        assert_eq!(fixture.syncer.num_sync_calls(), 0);
        assert!(fixture.mqtt_client.get_calls().is_empty());
    }
}

pub mod handle_sync_events {
    use super::*;

    #[tokio::test]
    async fn sync_request_unserializable() {
        let fixture = Fixture::new(Device::default()).await;

        fixture
            .handle(&publish(topics::device_sync("device_id"), "invalid"))
            .await;

        assert_eq!(fixture.syncer.num_sync_calls(), 1);
    }

    #[tokio::test]
    async fn sync_request_is_synced() {
        let fixture = Fixture::new(Device::default()).await;
        handle_sync_request(&fixture, true).await;
        assert_eq!(fixture.syncer.num_sync_calls(), 0);
    }

    #[tokio::test]
    async fn sync_request_is_not_synced() {
        let fixture = Fixture::new(Device::default()).await;
        handle_sync_request(&fixture, false).await;
        assert_eq!(fixture.syncer.num_sync_calls(), 1);
    }

    #[tokio::test]
    async fn sync_error() {
        let fixture = Fixture::new(Device::default()).await;
        fixture.syncer.set_sync(|| {
            Err(SyncErr::MockErr(SyncMockErr {
                is_network_conn_err: false,
            }))
        });

        handle_sync_request(&fixture, false).await;

        assert_eq!(fixture.syncer.num_sync_calls(), 1);
    }

    async fn handle_sync_request(fixture: &Fixture, is_synced: bool) {
        let payload = serde_json::to_vec(&SyncDevice { is_synced }).unwrap();
        fixture
            .handle(&publish(topics::device_sync("device_id"), payload))
            .await;
    }
}

pub mod handle_ping_events {
    use super::*;

    #[tokio::test]
    async fn ping_request_unserializable() {
        let fixture = Fixture::new(Device::default()).await;

        fixture
            .handle(&publish(topics::device_ping("device_id"), "invalid"))
            .await;

        let pong_topic = topics::device_pong("device_id");
        assert_eq!(fixture.mqtt_client.num_publish_calls_to(&pong_topic), 0);
    }

    #[tokio::test]
    async fn a_failed_pong_is_not_retried() {
        let mut fixture = Fixture::new(Device::default()).await;
        fixture.mqtt_client.publish_fn = Box::new(mqtt_err);

        fixture.handle(&ping()).await;

        let pong_topic = topics::device_pong("device_id");
        assert_eq!(fixture.mqtt_client.num_publish_calls_to(&pong_topic), 1);
    }

    #[tokio::test]
    async fn pong_success() {
        let fixture = Fixture::new(Device::default()).await;

        fixture.handle(&ping()).await;

        let pong_topic = topics::device_pong("device_id");
        assert_eq!(fixture.mqtt_client.num_publish_calls_to(&pong_topic), 1);
    }

    fn ping() -> Event {
        let payload = Ping {
            message_id: "123e4567-e89b-12d3-a456-426614174000".to_string(),
            timestamp: Utc::now().to_rfc3339(),
        };
        let payload = serde_json::to_vec(&payload).unwrap();
        publish(topics::device_ping("device_id"), payload)
    }
}
