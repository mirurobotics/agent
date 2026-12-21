// standard crates
use std::sync::Arc;
use std::time::Duration;

// internal crates
use crate::mocks::{error::SleepController, syncer::MockSyncer};
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::disk::{self, Layout};
use miru_daemon::models::Device;
use miru_daemon::sync::errors::MockErr as SyncMockErr;
use miru_daemon::sync::syncer::{CooldownEnd, State, SyncEvent, SyncFailure};
use miru_daemon::sync::SyncErr;
use miru_daemon::workers::poller;

// external crates
use chrono::{TimeDelta, Utc};

pub mod run {
    use super::*;

    struct Poller {
        syncer: Arc<MockSyncer>,
        sleep_ctrl: Arc<SleepController>,
        device_file: Arc<disk::Device>,
        _dir: test_dirs::TempDir,
    }

    impl Poller {
        async fn spawn(options: &poller::Options) -> Self {
            let dir = test_dirs::temp("testing").unwrap();
            let layout = Layout::new(dir.to_dir());

            let (device_file, _) =
                disk::Device::spawn_with_default(64, layout.device(), Device::default())
                    .await
                    .unwrap();
            let device_file = Arc::new(device_file);
            let syncer = Arc::new(MockSyncer::default());
            let sleep_ctrl = Arc::new(SleepController::new());

            let options_for_spawn = options.clone();
            let syncer_for_spawn = syncer.clone();
            let sleep_ctrl_for_spawn = sleep_ctrl.clone();
            let device_for_spawn = device_file.clone();
            let _handle = tokio::spawn(async move {
                poller::run(
                    &options_for_spawn,
                    syncer_for_spawn.as_ref(),
                    &device_for_spawn,
                    sleep_ctrl_for_spawn.sleep_fn(),
                    Box::pin(std::future::pending::<()>()),
                )
                .await;
            });

            Self {
                syncer,
                sleep_ctrl,
                device_file,
                _dir: dir,
            }
        }
    }

    #[tokio::test]
    async fn syncer_not_in_cooldown() {
        let options = poller::Options::default();
        let p = Poller::spawn(&options).await;

        let secs_since_last_sync = 30;
        let state = State {
            last_attempted_sync_at: Utc::now() - TimeDelta::seconds(secs_since_last_sync),
            last_synced_at: Utc::now(),
            cooldown_ends_at: Utc::now(),
            err_streak: 0,
        };
        p.syncer.set_state(state);

        // these sleeps should wait for the polling interval since it exceeds the syncer
        let expected_sleep_secs = options.poll_interval_secs - secs_since_last_sync;
        // cooldown
        for i in 0..10 {
            p.sleep_ctrl.await_sleep().await;
            let last_sleep = p.sleep_ctrl.get_last_attempted_sleep().unwrap();
            assert_sleep_near(last_sleep, expected_sleep_secs);
            assert_eq!(p.syncer.num_sync_calls(), i + 1);
            p.sleep_ctrl.release().await;
        }

        // these sleeps should still wait for the polling interval starting from the
        // last sync attempt since errors are logged & ignored
        p.syncer.set_sync(|| Err(sync_err(true)));
        for i in 0..10 {
            p.sleep_ctrl.await_sleep().await;
            let last_sleep = p.sleep_ctrl.get_last_attempted_sleep().unwrap();
            assert_sleep_near(last_sleep, expected_sleep_secs);
            assert_eq!(p.syncer.num_sync_calls(), i + 11);
            p.sleep_ctrl.release().await;
        }

        p.syncer.set_sync(|| Err(sync_err(false)));
        for i in 0..10 {
            p.sleep_ctrl.await_sleep().await;
            let last_sleep = p.sleep_ctrl.get_last_attempted_sleep().unwrap();
            assert_sleep_near(last_sleep, expected_sleep_secs);
            assert_eq!(p.syncer.num_sync_calls(), i + 21);
            p.sleep_ctrl.release().await;
        }
    }

    fn assert_sleep_near(sleep: Duration, expected_secs: i64) {
        assert!(sleep.as_secs() <= expected_secs as u64);
        assert!(sleep.as_secs() >= expected_secs as u64 - 1);
    }

    fn sync_err(is_network_conn_err: bool) -> SyncErr {
        SyncErr::MockErr(SyncMockErr {
            is_network_conn_err,
        })
    }

    #[tokio::test]
    async fn syncer_in_cooldown() {
        let options = poller::Options {
            poll_interval_secs: 30,
        };
        let p = Poller::spawn(&options).await;

        let secs_until_cooldown = 120;
        let state = State {
            last_attempted_sync_at: Utc::now(),
            last_synced_at: Utc::now(),
            cooldown_ends_at: Utc::now() + TimeDelta::seconds(secs_until_cooldown),
            err_streak: 0,
        };
        p.syncer.set_state(state);

        // these sleeps should wait for the syncer cooldown to end since it's greater
        // than the polling interval
        for _ in 0..10 {
            p.sleep_ctrl.await_sleep().await;
            let last_sleep = p.sleep_ctrl.get_last_attempted_sleep().unwrap();
            assert_sleep_near(last_sleep, secs_until_cooldown);
            assert_eq!(p.syncer.num_sync_calls(), 0); // syncer in cooldown
            p.sleep_ctrl.release().await;
        }

        // these sleeps should still wait for the syncer cooldown to end since errors
        // are logged & ignored
        p.syncer.set_sync(|| Err(sync_err(true)));
        for _ in 0..10 {
            p.sleep_ctrl.await_sleep().await;
            let last_sleep = p.sleep_ctrl.get_last_attempted_sleep().unwrap();
            assert_sleep_near(last_sleep, secs_until_cooldown);
            assert_eq!(p.syncer.num_sync_calls(), 0); // syncer in cooldown
            p.sleep_ctrl.release().await;
        }

        p.syncer.set_sync(|| Err(sync_err(false)));
        for _ in 0..10 {
            p.sleep_ctrl.await_sleep().await;
            let last_sleep = p.sleep_ctrl.get_last_completed_sleep().unwrap();
            assert_sleep_near(last_sleep, secs_until_cooldown);
            assert_eq!(p.syncer.num_sync_calls(), 0); // syncer in cooldown
            p.sleep_ctrl.release().await;
        }
    }

    #[tokio::test]
    async fn sync_success_event_updates_last_synced_at() {
        let p = Poller::spawn(&poller::Options::default()).await;

        let secs_since_last_sync = 30;
        let state = State {
            last_attempted_sync_at: Utc::now() - TimeDelta::seconds(secs_since_last_sync),
            last_synced_at: Utc::now(),
            cooldown_ends_at: Utc::now(),
            err_streak: 0,
        };
        p.syncer.set_state(state);

        let syncer_tx = p.syncer.get_transmitter();

        // wait for the poller to enter sleep after initial sync
        p.sleep_ctrl.await_sleep().await;

        // verify last_synced_at is at UNIX_EPOCH before the event
        let device_before = p.device_file.read().await.unwrap();
        assert_eq!(
            device_before.last_synced_at,
            chrono::DateTime::<Utc>::UNIX_EPOCH
        );

        // send SyncSuccess event while the poller is sleeping
        let before_event = Utc::now();
        syncer_tx.send(SyncEvent::SyncSuccess).unwrap();
        p.sleep_ctrl.release().await;

        // wait for the poller to process the event and re-enter sleep
        p.sleep_ctrl.await_sleep().await;

        // verify last_synced_at was updated
        let device_after = p.device_file.read().await.unwrap();
        assert!(
            device_after.last_synced_at >= before_event,
            "last_synced_at should be updated after SyncSuccess event"
        );
        assert!(device_after.last_synced_at <= Utc::now());
    }

    #[tokio::test]
    async fn cooldown_end_from_deployment_wait_triggers_sync() {
        let p = Poller::spawn(&poller::Options::default()).await;

        let state = State {
            last_attempted_sync_at: Utc::now(),
            last_synced_at: Utc::now(),
            cooldown_ends_at: Utc::now() - TimeDelta::seconds(10),
            err_streak: 0,
        };
        p.syncer.set_state(state);

        let syncer_tx = p.syncer.get_transmitter();

        // wait for the poller to enter sleep after initial sync
        p.sleep_ctrl.await_sleep().await;
        let sync_calls_before = p.syncer.num_sync_calls();

        // send DeploymentWait cooldown end event
        syncer_tx
            .send(SyncEvent::CooldownEnd(CooldownEnd::DeploymentWait))
            .unwrap();
        p.sleep_ctrl.release().await;

        // wait for the poller to process the event and re-enter sleep
        p.sleep_ctrl.await_sleep().await;

        // DeploymentWait should trigger a sync
        assert!(
            p.syncer.num_sync_calls() > sync_calls_before,
            "CooldownEnd::DeploymentWait should trigger a sync"
        );
    }

    #[tokio::test]
    async fn ignored_syncer_events() {
        let options = poller::Options::default();
        let p = Poller::spawn(&options).await;

        let secs_since_last_sync = 30;
        let state = State {
            last_attempted_sync_at: Utc::now() - TimeDelta::seconds(secs_since_last_sync),
            last_synced_at: Utc::now(),
            cooldown_ends_at: Utc::now(),
            err_streak: 0,
        };
        p.syncer.set_state(state);

        let syncer_tx = p.syncer.get_transmitter();

        let expected_sleep_secs = options.poll_interval_secs - secs_since_last_sync;
        let expected_sync_calls = 1; // only the first sync occurs
        for event in [
            SyncEvent::SyncSuccess,
            SyncEvent::SyncFailed(SyncFailure {
                is_network_conn_err: true,
            }),
            SyncEvent::CooldownEnd(CooldownEnd::SyncSuccess),
        ] {
            for _ in 0..10 {
                p.sleep_ctrl.await_sleep().await;
                let last_sleep = p.sleep_ctrl.get_last_attempted_sleep().unwrap();
                assert_sleep_near(last_sleep, expected_sleep_secs);
                assert_eq!(p.syncer.num_sync_calls(), expected_sync_calls);
                syncer_tx.send(event.clone()).unwrap();
            }
        }
    }

    #[tokio::test]
    async fn syncer_cooldown_end_from_sync_failure_event() {
        let options = poller::Options::default();
        let p = Poller::spawn(&options).await;

        let secs_since_last_sync = 45;
        let state = State {
            last_attempted_sync_at: Utc::now() - TimeDelta::seconds(secs_since_last_sync),
            last_synced_at: Utc::now(),
            cooldown_ends_at: Utc::now() - TimeDelta::seconds(10),
            err_streak: 0,
        };
        p.syncer.set_state(state);

        let syncer_tx = p.syncer.get_transmitter();

        let expected_sleep_secs = options.poll_interval_secs - secs_since_last_sync;
        let mut expected_sync_calls = 0; // only the first sync occurs
        for _ in 0..10 {
            expected_sync_calls += 1;
            p.sleep_ctrl.await_sleep().await;
            let last_attempted_sleep = p.sleep_ctrl.get_last_attempted_sleep().unwrap();
            assert_sleep_near(last_attempted_sleep, expected_sleep_secs);
            assert_eq!(p.syncer.num_sync_calls(), expected_sync_calls);
            syncer_tx
                .send(SyncEvent::CooldownEnd(CooldownEnd::SyncFailure))
                .unwrap();
        }
    }
}
