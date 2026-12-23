// internal crates
use crate::mocks::{mqtt_client::MockClient, syncer::MockSyncer};
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::disk::{self, Layout};
use miru_daemon::models::{Device, DeviceStatus};
use miru_daemon::mqtt::errors::MockErr;
use miru_daemon::mqtt::{topics, MQTTError};
use miru_daemon::sync::syncer::{CooldownEnd, SyncEvent, SyncFailure};
use miru_daemon::workers::mqtt_events::{handle_event, handle_syncer_event};

// external crates
use chrono::Utc;
use rumqttc::{ConnAck, ConnectReturnCode, Event, Incoming};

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
