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
    client::poll,
    errors::*,
    options::{ConnectAddress, Credentials, Options as MqttOptions},
};
use crate::sync::{
    syncer::{next_sync_event, SyncEvent},
    SyncerExt,
};
use crate::workers::mqtt_events::{handle_event, handle_syncer_event};

// external crates
use rumqttc::{Event, EventLoop};
use secrecy::SecretString;
use tokio::sync::watch;
use tracing::{debug, error, info};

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

    let mut startup = init_state(options, token_mngr, syncer, device_stor).await;

    loop {
        tokio::select! {
            event = next_sync_event(&mut startup.syncer_subscriber) => {
                if let Some(event) = event {
                    handle_syncer_event(&event, &startup.device.id, &startup.state.client).await;
                } else {
                    error!("syncer event stream ended; disabling event subscription");
                    startup.syncer_subscriber = None;
                }
            }

            mqtt_result = poll(&mut startup.state.eventloop) => {
                startup.state = handle_poll_result(
                    startup.state,
                    mqtt_result,
                    &startup.device,
                    token_mngr,
                    syncer,
                    options,
                    device_stor,
                ).await;
            }
        }

        let cooldown_secs = cooldown::calc(&options.backoff, startup.state.err_streak);
        let cooldown_duration = Duration::from_secs(cooldown_secs as u64);
        sleep_fn(cooldown_duration).await;
    }
}

struct Startup {
    state: State,
    device: Arc<models::Device>,
    syncer_subscriber: Option<watch::Receiver<SyncEvent>>,
}

async fn init_state<TokenManagerT: TokenManagerExt, SyncerT: SyncerExt>(
    options: &Options,
    token_mngr: &TokenManagerT,
    syncer: &SyncerT,
    device_stor: &disk::Device,
) -> Startup {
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

    let connection = init_client(
        &device.id,
        &device.session_id,
        token_mngr,
        options.broker_address.clone(),
    )
    .await;

    Startup {
        state: State {
            client: connection.client,
            eventloop: connection.eventloop,
            err_streak: 0,
        },
        device,
        syncer_subscriber,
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
            handle_event(&event, &state.client, syncer, &device.id, device_stor).await;
            state.err_streak = 0;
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

pub struct State {
    pub client: mqtt::Client,
    pub eventloop: EventLoop,
    pub err_streak: u32,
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
        state.err_streak
    } else {
        state.err_streak + 1
    };

    mark_device_offline(device_stor).await;

    if err.is_authentication_error() {
        error!("authentication error while polling backend for sync command via mqtt: {err:?}");
        info!("attempting to refresh token");
        if let Err(err) = token_mngr.refresh_token().await {
            error!("error refreshing token for backend sync worker: {err:?}");
        }
        let connection = init_client(
            &device.id,
            &device.session_id,
            token_mngr,
            broker_address.clone(),
        )
        .await;
        state.client = connection.client;
        state.eventloop = connection.eventloop;
        state
    } else if err.is_network_conn_err() {
        debug!("network connection error while polling backend for sync command via mqtt: {err:?}");
        state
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
) -> mqtt::Connection {
    let token = match token_mngr.get_token().await {
        Ok(token) => token.token.clone(),
        Err(_) => authn::Token::default().token,
    };

    let credentials = Credentials {
        username: device_session_id.to_string(),
        password: SecretString::from(token),
    };
    let options = MqttOptions::new(credentials)
        .with_connect_address(broker_address)
        .with_client_id(device_id.to_string());
    let connection = mqtt::Connection::new(&options);

    if let Err(err) = mqtt::device::subscribe_all(&connection.client, device_id).await {
        error!("error subscribing to device topic: {err:?}");
    };

    connection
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

#[cfg(test)]
mod tests {
    // internal crates
    use super::*;
    use crate::test_utils::{
        filesys::dirs as test_dirs, mqtt as test_mqtt, syncer::MockSyncer,
        token_manager::MockTokenManager,
    };

    // external crates
    use rumqttc::Incoming;

    #[tokio::test]
    async fn a_good_event_resets_the_error_streak() {
        let dir = test_dirs::temp("mqtt_streak").unwrap();
        let layout = disk::Layout::new(dir.to_dir());
        let device = models::Device::default();
        let (device_stor, _) =
            disk::Device::spawn_with_default(64, layout.device(), device.clone())
                .await
                .unwrap();
        let connection = mqtt::Connection::new(&test_mqtt::options());
        let state = State {
            client: connection.client,
            eventloop: connection.eventloop,
            err_streak: 3,
        };

        let state = handle_poll_result(
            state,
            Ok(Event::Incoming(Incoming::PingResp)),
            &device,
            &MockTokenManager::new(authn::Token::default()),
            &MockSyncer::default(),
            &Options::default(),
            &device_stor,
        )
        .await;

        assert_eq!(state.err_streak, 0);
    }
}
