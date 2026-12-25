// standard crates
use std::sync::Arc;
use std::time::Duration;

// internal crates
use crate::mocks::{syncer::MockSyncer, token_manager::MockTokenManager};
use crate::test_utils::{filesys::dirs as test_dirs, mqtt as test_mqtt, worker::WorkerHarness};
use miru_daemon::authn::errors::MockError as AuthnMockError;
use miru_daemon::authn::{AuthnErr, Token};
use miru_daemon::disk::{self, Layout};
use miru_daemon::models::{Device, DeviceStatus};
use miru_daemon::mqtt::client::Connection;
use miru_daemon::mqtt::errors::MockErr;
use miru_daemon::mqtt::options::{ConnectAddress, Protocol};
use miru_daemon::mqtt::MQTTError;
use miru_daemon::network::MqttHost;
use miru_daemon::workers::mqtt::{self, handle_error};

// external crates
use chrono::Utc;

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
        let device_file = disk::Device::spawn_with_default(64, layout.device(), device.clone())
            .await
            .unwrap()
            .handle;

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

fn authn_err() -> AuthnErr {
    AuthnErr::MockError(AuthnMockError {
        is_network_conn_err: false,
        trace: miru_daemon::trace!(),
    })
}

pub mod run {
    use super::*;

    #[tokio::test]
    async fn keeps_polling_without_syncer_events() {
        let unsubscribable = MockSyncer::default();
        unsubscribable.set_subscribe_fail(true);
        let ended = MockSyncer::default();
        ended.drop_transmitter();

        for syncer in [unsubscribable, ended] {
            let Fixture {
                device_file,
                token_mngr,
                _dir,
                ..
            } = Fixture::new(DeviceStatus::Online).await;
            let device_file = Arc::new(device_file);
            let worker = spawn_worker(device_file.clone(), token_mngr, syncer);

            tokio::time::timeout(Duration::from_secs(5), async {
                while device_file.read().await.unwrap().status == DeviceStatus::Online {
                    worker.sleep.await_sleep().await;
                    worker.sleep.release().await;
                }
            })
            .await
            .expect("the worker stopped polling the broker");

            worker.shutdown().await;
        }
    }

    fn spawn_worker(
        device_file: Arc<disk::Device>,
        token_mngr: MockTokenManager,
        syncer: MockSyncer,
    ) -> WorkerHarness {
        let loopback = MqttHost::new("127.0.0.1").unwrap();
        let options = mqtt::Options {
            broker_address: ConnectAddress::new(loopback, Protocol::TCP, 1).unwrap(),
            ..mqtt::Options::default()
        };
        WorkerHarness::spawn(|sleep, shutdown_signal| async move {
            mqtt::run(
                &options,
                &token_mngr,
                &syncer,
                &device_file,
                sleep.sleep_fn(),
                Box::pin(shutdown_signal),
            )
            .await;
        })
    }
}

pub mod handle_mqtt_error {
    use super::*;

    #[tokio::test]
    async fn authentication_error_triggers_token_refresh() {
        let fixture = Fixture::new(DeviceStatus::Offline).await;
        let error = MQTTError::MockErr(MockErr {
            is_authentication_error: true,
            is_network_conn_err: false,
        });

        let options = test_mqtt::options();
        let connection = Connection::new(&options);
        let created_at = connection.client.created_at;

        let before_patch = Utc::now();
        let state = mqtt::State {
            connection,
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

        assert_ne!(state.connection.client.created_at, created_at);

        let device = fixture.device_file.read().await.unwrap();
        assert_eq!(device.status, DeviceStatus::Offline);
        assert!(
            device.last_disconnected_at <= before_patch,
            "a device that was already offline should keep its disconnect time"
        );
    }

    #[tokio::test]
    async fn a_failed_token_refresh_still_reconnects() {
        let fixture = Fixture::new(DeviceStatus::Offline).await;
        fixture
            .token_mngr
            .set_refresh_token(Box::new(|| Err(authn_err())));
        fixture.token_mngr.fail_next_get_token(authn_err());
        let error = MQTTError::MockErr(MockErr {
            is_authentication_error: true,
            is_network_conn_err: false,
        });

        let options = test_mqtt::options();
        let connection = Connection::new(&options);
        let created_at = connection.client.created_at;

        let state = handle_error(
            mqtt::State {
                connection,
                err_streak: 0,
            },
            error,
            &fixture.device,
            &fixture.token_mngr,
            &options.connect_address,
            &fixture.device_file,
        )
        .await;

        assert_eq!(state.err_streak, 1);
        assert_ne!(state.connection.client.created_at, created_at);
    }

    #[tokio::test]
    async fn generic_error_increments_streak_and_sets_offline() {
        let fixture = Fixture::new(DeviceStatus::Online).await;
        let error = MQTTError::MockErr(MockErr {
            is_authentication_error: false,
            is_network_conn_err: false,
        });

        let options = test_mqtt::options();
        let connection = Connection::new(&options);
        let created_at = connection.client.created_at;

        let before_patch = Utc::now();
        let state = mqtt::State {
            connection,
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

        assert_eq!(state.connection.client.created_at, created_at);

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
        let connection = Connection::new(&options);
        let created_at = connection.client.created_at;

        let before_patch = Utc::now();
        let state = mqtt::State {
            connection,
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

        assert_eq!(state.connection.client.created_at, created_at);

        let device = fixture.device_file.read().await.unwrap();
        assert_eq!(device.status, DeviceStatus::Offline);
        assert!(device.last_disconnected_at >= before_patch);
        assert!(device.last_disconnected_at <= Utc::now());
    }
}
