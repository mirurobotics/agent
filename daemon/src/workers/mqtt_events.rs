// internal crates
use crate::disk;
use crate::models::device;
use crate::mqtt::{
    self,
    client::ClientI,
    device::{Ping, SyncDevice},
    topics,
};
use crate::sync::{syncer::SyncEvent, SyncerExt};

// external crates
use rumqttc::{ConnectReturnCode, Event, Incoming, Publish};
use tracing::{error, info, warn};

pub async fn handle_syncer_event<ClientT: ClientI>(
    event: &SyncEvent,
    device_id: &str,
    mqtt_client: &ClientT,
) {
    if !matches!(event, SyncEvent::SyncSuccess) {
        return;
    }

    match mqtt::device::publish_sync(mqtt_client, device_id).await {
        Ok(_) => {
            info!("successfully published device sync to backend");
        }
        Err(err) => {
            error!("error publishing device sync: {err:?}");
        }
    }
}

pub type ErrStreak = u32;

pub async fn handle_event<ClientT: ClientI, SyncerT: SyncerExt>(
    event: &Event,
    mqtt_client: &ClientT,
    syncer: &SyncerT,
    device_id: &str,
    device_stor: &disk::Device,
) -> ErrStreak {
    let err_streak = 0;

    match event {
        Event::Incoming(Incoming::ConnAck(connack)) => {
            if connack.code != ConnectReturnCode::Success {
                return err_streak;
            }
            info!("Established connection to mqtt broker");
            let _ = device_stor.patch(device::Updates::connected()).await;

            if let Err(err) = mqtt::device::subscribe_all(mqtt_client, device_id).await {
                error!("error subscribing to device topic: {err:?}");
            };
        }
        Event::Incoming(Incoming::Disconnect) => {
            info!("Disconnected from mqtt broker");
            let _ = device_stor.patch(device::Updates::disconnected()).await;
        }

        Event::Incoming(Incoming::Publish(publish)) => {
            handle_publish(publish, mqtt_client, syncer, device_id).await;
        }

        _ => {}
    }

    err_streak
}

async fn handle_publish<ClientT: ClientI, SyncerT: SyncerExt>(
    publish: &Publish,
    mqtt_client: &ClientT,
    syncer: &SyncerT,
    device_id: &str,
) {
    let topic = topics::parse_subscription(device_id, &publish.topic);
    match topic {
        topics::SubscriptionTopics::Sync => {
            handle_sync_event(publish, syncer).await;
        }
        topics::SubscriptionTopics::Ping => {
            handle_ping_event(publish, mqtt_client, device_id).await;
        }
        topics::SubscriptionTopics::Unknown => {
            debug_assert!(false, "unknown topic: {}", publish.topic);
            warn!("unknown topic: {}", publish.topic);
        }
    }
}

async fn handle_sync_event<SyncerT: SyncerExt>(publish: &Publish, syncer: &SyncerT) {
    let is_synced = match serde_json::from_slice::<SyncDevice>(&publish.payload) {
        Ok(sync_req) => sync_req.is_synced,
        Err(err) => {
            error!("error deserializing sync request: {err:?}");
            false
        }
    };
    if is_synced {
        return;
    }
    if let Err(err) = syncer.sync_if_not_in_cooldown().await {
        error!("error syncing device: {err:?}");
    }
}

async fn handle_ping_event<ClientT: ClientI>(publish: &Publish, client: &ClientT, device_id: &str) {
    let message_id = match serde_json::from_slice::<Ping>(&publish.payload) {
        Ok(ping) => {
            info!(
                "received ping request at {} with message id {}",
                ping.timestamp, ping.message_id,
            );
            ping.message_id
        }
        Err(err) => {
            error!("error deserializing ping request: {err:?}");
            return;
        }
    };
    if let Err(err) = mqtt::device::publish_pong(client, device_id, message_id).await {
        error!("error publishing ping response: {err:?}");
    } else {
        info!("successfully published ping response");
    }
}
