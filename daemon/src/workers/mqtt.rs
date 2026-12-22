// standard crates
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

// internal crates
use crate::authn::{self, TokenManagerExt};
use crate::cooldown;
use crate::disk;
use crate::errors::*;
use crate::models::{self, device};
use crate::mqtt::{
    self,
    client::{poll, ClientI},
    device::{Ping, SyncDevice},
    errors::*,
    options::{ConnectAddress, Credentials, Options as MqttOptions},
    topics,
};
use crate::sync::{
    syncer::{next_sync_event, SyncEvent},
    SyncerExt,
};

// external crates
use rumqttc::{ConnectReturnCode, Event, EventLoop, Incoming, Publish};
use secrecy::SecretString;
use tokio::sync::watch;
use tracing::{debug, error, info, warn};

#[derive(Debug, Clone)]
pub struct Options {
    pub backoff: cooldown::Backoff,
    pub broker_address: ConnectAddress,
}

impl Default for Options {
    fn default() -> Self {
        let five_mins = 5 * 60;
        Self {
            backoff: cooldown::Backoff {
                base_secs: 1,
                growth_factor: 2,
                max_secs: five_mins,
            },
            broker_address: ConnectAddress::default(),
        }
    }
}

pub async fn run<F, Fut, TokenManagerT: TokenManagerExt, SyncerT: SyncerExt>(
    options: &Options,
    token_mngr: &TokenManagerT,
    syncer: &SyncerT,
    device_stor: &disk::Device,
    sleep_fn: F,
    mut shutdown_signal: Pin<Box<impl Future<Output = ()> + Send + 'static>>,
) where
    F: Fn(Duration) -> Fut,
    Fut: Future<Output = ()> + Send,
{
    tokio::select! {
        _ = shutdown_signal.as_mut() => {
            info!("MQTT worker shutdown complete");
        }
        // doesn't return but we do need to run it in the background
        _ = run_impl(
            options,
            token_mngr,
            syncer,
            device_stor,
            sleep_fn,
        ) => {}
    }
}

pub async fn run_impl<F, Fut, TokenManagerT: TokenManagerExt, SyncerT: SyncerExt>(
    options: &Options,
    token_mngr: &TokenManagerT,
    syncer: &SyncerT,
    device_stor: &disk::Device,
    sleep_fn: F,
) where
    F: Fn(Duration) -> Fut,
    Fut: Future<Output = ()> + Send,
{
    info!("Running mqtt worker");

    let (mut state, device, mut syncer_subscriber) =
        init_state(options, token_mngr, syncer, device_stor).await;

    loop {
        tokio::select! {
            // listen for syncer events from the syncer worker (this device)
            event = next_sync_event(&mut syncer_subscriber) => {
                if let Some(event) = event {
                    handle_syncer_event(&event, &device.id, &state.client).await;
                } else {
                    error!("syncer event stream ended; disabling event subscription");
                    syncer_subscriber = None;
                }
            }

            // listen for sync commands from the backend (via mqtt broker)
            mqtt_result = poll(&mut state.eventloop) => {
                state = handle_poll_result(
                    state,
                    mqtt_result,
                    &device,
                    token_mngr,
                    syncer,
                    options,
                    device_stor,
                ).await;
            }
        }

        // sleep for the cooldown period to prevent throttling from mqtt errors
        let cooldown_secs = cooldown::calc(&options.backoff, state.err_streak);
        let cooldown_duration = Duration::from_secs(cooldown_secs as u64);
        sleep_fn(cooldown_duration).await;
    }
}

async fn init_state<TokenManagerT: TokenManagerExt, SyncerT: SyncerExt>(
    options: &Options,
    token_mngr: &TokenManagerT,
    syncer: &SyncerT,
    device_stor: &disk::Device,
) -> (
    State,
    Arc<models::Device>,
    Option<watch::Receiver<SyncEvent>>,
) {
    // subscribe to syncer events
    let syncer_subscriber = match syncer.subscribe().await {
        Ok(subscriber) => Some(subscriber),
        Err(err) => {
            error!("error subscribing to syncer events: {err:?}; disabling event subscription");
            None
        }
    };

    let device = device_stor
        .read()
        .await
        .unwrap_or_else(|_| Arc::new(models::Device::default()));

    // create the mqtt client
    let (mqtt_client, eventloop) = init_client(
        &device.id,
        &device.session_id,
        token_mngr,
        options.broker_address.clone(),
    )
    .await;

    let state = State {
        client: mqtt_client,
        eventloop,
        err_streak: 0,
    };

    (state, device, syncer_subscriber)
}

pub async fn handle_syncer_event<ClientT: ClientI>(
    event: &SyncEvent,
    device_id: &str,
    mqtt_client: &ClientT,
) {
    if !matches!(event, SyncEvent::SyncSuccess) {
        return;
    }

    // whenever the syncer has synced, we need to publish this synchronization to the
    // backend
    match mqtt::device::publish_sync(mqtt_client, device_id).await {
        Ok(_) => {
            info!("successfully published device sync to backend");
        }
        Err(err) => {
            error!("error publishing device sync: {err:?}");
        }
    }
}

async fn handle_poll_result<TokenManagerT: TokenManagerExt, SyncerT: SyncerExt>(
    mut state: State,
    mqtt_result: Result<Event, MQTTError>,
    device: &models::Device,
    token_mngr: &TokenManagerT,
    syncer: &SyncerT,
    options: &Options,
    device_stor: &disk::Device,
) -> State {
    match mqtt_result {
        Ok(event) => {
            state.err_streak =
                handle_event(&event, &state.client, syncer, &device.id, device_stor).await;
            state
        }
        Err(err) => {
            handle_error(
                state,
                err,
                device,
                token_mngr,
                &options.broker_address,
                device_stor,
            )
            .await
        }
    }
}

type ErrStreak = u32;

pub async fn handle_event<ClientT: ClientI, SyncerT: SyncerExt>(
    event: &Event,
    mqtt_client: &ClientT,
    syncer: &SyncerT,
    device_id: &str,
    device_stor: &disk::Device,
) -> ErrStreak {
    let err_streak = 0;

    match event {
        // update the device connection status on successful connections
        Event::Incoming(Incoming::ConnAck(connack)) => {
            if connack.code != ConnectReturnCode::Success {
                return err_streak;
            }
            info!("Established connection to mqtt broker");
            let _ = device_stor.patch(device::Updates::connected()).await;

            // Re-subscribe on every successful (re)connect. rumqttc auto-reconnects
            // internally without replaying subscribes, and the broker may have
            // discarded session state, so we must restate our subscriptions here.
            if let Err(err) = mqtt::device::subscribe_all(mqtt_client, device_id).await {
                error!("error subscribing to device topic: {err:?}");
            };
        }
        // update the device connection status on successful disconnections
        Event::Incoming(Incoming::Disconnect) => {
            info!("Disconnected from mqtt broker");
            let _ = device_stor.patch(device::Updates::disconnected()).await;
        }

        // sync the device if the payload is a sync request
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

pub struct State {
    pub client: mqtt::Client,
    pub eventloop: EventLoop,
    pub err_streak: ErrStreak,
}

pub async fn handle_error<TokenManagerT: TokenManagerExt>(
    mut state: State,
    err: MQTTError,
    device: &models::Device,
    token_mngr: &TokenManagerT,
    broker_address: &ConnectAddress,
    device_stor: &disk::Device,
) -> State {
    state.err_streak = if err.is_network_conn_err() {
        // don't increment the error streak on network connection errors
        state.err_streak
    } else {
        state.err_streak + 1
    };

    // update the device to be offline
    mark_device_offline(device_stor).await;

    // auth error -> refresh token and reinitialize the mqtt client
    if err.is_authentication_error() {
        error!("authentication error while polling backend for sync command via mqtt: {err:?}");
        info!("attempting to refresh token");
        if let Err(err) = token_mngr.refresh_token().await {
            error!("error refreshing token for backend sync worker: {err:?}");
        }
        let (mqtt_client, eventloop) = init_client(
            &device.id,
            &device.session_id,
            token_mngr,
            broker_address.clone(),
        )
        .await;
        state.client = mqtt_client;
        state.eventloop = eventloop;
        state
    }
    // network connection error -> ignore
    else if err.is_network_conn_err() {
        debug!("network connection error while polling backend for sync command via mqtt: {err:?}");
        state
    // other errors -> log
    } else {
        error!("error polling backend for sync command via mqtt: {err:?}");
        state
    }
}

async fn init_client<TokenManagerT: TokenManagerExt>(
    device_id: &str,
    device_session_id: &str,
    token_mngr: &TokenManagerT,
    broker_address: ConnectAddress,
) -> (mqtt::Client, EventLoop) {
    // update the mqtt password
    let token = match token_mngr.get_token().await {
        Ok(token) => token.token.clone(),
        Err(_) => authn::Token::default().token,
    };

    // initialize the mqtt client
    let credentials = Credentials {
        username: device_session_id.to_string(),
        password: SecretString::from(token),
    };
    let options = MqttOptions::new(credentials)
        .with_connect_address(broker_address)
        .with_client_id(device_id.to_string());
    let (mqtt_client, eventloop) = mqtt::Client::new(&options);

    // subscribe to device synchronization updates
    if let Err(err) = mqtt::device::subscribe_all(&mqtt_client, device_id).await {
        error!("error subscribing to device topic: {err:?}");
    };

    (mqtt_client, eventloop)
}

async fn mark_device_offline(device_stor: &disk::Device) {
    match device_stor.read().await {
        Ok(device) => {
            if device.status == models::DeviceStatus::Online {
                let _ = device_stor.patch(device::Updates::disconnected()).await;
            }
        }
        Err(_) => {
            let _ = device_stor.patch(device::Updates::disconnected()).await;
        }
    }
}
