// standard crates
use std::sync::Arc;
use std::time::Duration;

// internal crates
use crate::mocks::{
    error::SleepController,
    token_manager::{MockTokenManager, TokenManagerCall},
};
use miru_daemon::authn::errors::MockError;
use miru_daemon::authn::{AuthnErr, Token};
use miru_daemon::cooldown;
use miru_daemon::trace;
use miru_daemon::workers::token_refresh::{
    calc_refresh_wait, run_token_refresh_worker, TokenRefreshWorkerOptions,
};

// external crates
use chrono::{TimeDelta, Utc};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

pub mod run_refresh_token_worker {
    use super::*;

    const REFRESH_ADVANCE_SECS: i64 = 10 * 60; // 10 minutes
    const BACKOFF: cooldown::Backoff = cooldown::Backoff {
        base_secs: 30,
        growth_factor: 2,
        max_secs: 12 * 60 * 60,
    };

    struct Worker {
        token_mngr: Arc<MockTokenManager>,
        sleep_ctrl: Arc<SleepController>,
        shutdown_tx: broadcast::Sender<()>,
        handle: JoinHandle<()>,
    }

    impl Worker {
        fn spawn(token_mngr: Arc<MockTokenManager>) -> Self {
            let sleep_ctrl = Arc::new(SleepController::new());
            let (shutdown_tx, mut shutdown_rx) = broadcast::channel(1);
            let shutdown_signal = async move {
                let _ = shutdown_rx.recv().await;
            };

            let token_mngr_for_spawn = token_mngr.clone();
            let sleep_ctrl_for_spawn = sleep_ctrl.clone();
            let options = TokenRefreshWorkerOptions {
                refresh_advance_secs: REFRESH_ADVANCE_SECS,
                backoff: BACKOFF,
            };
            let handle = tokio::spawn(async move {
                run_token_refresh_worker(
                    &options,
                    token_mngr_for_spawn.as_ref(),
                    sleep_ctrl_for_spawn.sleep_fn(),
                    Box::pin(shutdown_signal),
                )
                .await;
            });

            Self {
                token_mngr,
                sleep_ctrl,
                shutdown_tx,
                handle,
            }
        }

        fn assert_num_calls(&self, expected: usize) {
            assert_eq!(self.token_mngr.num_get_token_calls(), expected);
            assert_eq!(self.token_mngr.num_refresh_token_calls(), expected);
        }

        async fn shutdown(self) {
            self.shutdown_tx.send(()).unwrap();
            self.handle.await.unwrap();
        }
    }

    fn expired_token_mngr() -> Arc<MockTokenManager> {
        Arc::new(MockTokenManager::new(Token {
            token: "token".to_string(),
            expires_at: Utc::now(),
        }))
    }

    fn refresh_err(is_network_conn_err: bool) -> AuthnErr {
        AuthnErr::MockError(MockError {
            is_network_conn_err,
            trace: trace!(),
        })
    }

    #[tokio::test]
    async fn success() {
        // create the token manager
        let token_mngr = expired_token_mngr();

        // run the worker
        let worker = Worker::spawn(token_mngr);

        // these sleeps should wait for the number of base secs since the token is
        // expired
        let mut expected_calls = 0;
        for _ in 0..10 {
            worker.sleep_ctrl.await_sleep().await;
            let last_sleep = worker.sleep_ctrl.get_last_attempted_sleep().unwrap();
            assert_eq!(last_sleep.as_secs(), BACKOFF.base_secs as u64);
            expected_calls += 1;
            worker.assert_num_calls(expected_calls);
            assert_eq!(
                worker.token_mngr.get_calls(),
                [TokenManagerCall::RefreshToken, TokenManagerCall::GetToken].repeat(expected_calls)
            );
            worker.sleep_ctrl.release().await;
        }

        // these sleeps should wait until token exp - refresh_advance_secs since we set
        // the token to expire in 100 minutes
        let token_exp_duration = TimeDelta::minutes(100);
        worker.token_mngr.set_token(Token {
            token: "token".to_string(),
            expires_at: Utc::now() + token_exp_duration,
        });
        worker.sleep_ctrl.release().await;
        for _ in 0..10 {
            worker.sleep_ctrl.await_sleep().await;
            let last_sleep = worker.sleep_ctrl.get_last_attempted_sleep().unwrap();
            let expected_sleep_secs = token_exp_duration.num_seconds() - REFRESH_ADVANCE_SECS;
            assert!(last_sleep.as_secs() <= expected_sleep_secs as u64);
            assert!(last_sleep.as_secs() >= expected_sleep_secs as u64 - 2);
            expected_calls += 1;
            worker.assert_num_calls(expected_calls);
            worker.sleep_ctrl.release().await;
        }

        // shutdown the token manager and refresh loop
        worker.shutdown().await;
    }

    #[tokio::test]
    async fn network_error() {
        // create the token manager
        let token_mngr = expired_token_mngr();
        token_mngr.set_refresh_token(Box::new(|| Err(refresh_err(true))));

        // run the worker
        let worker = Worker::spawn(token_mngr);

        // all sleeps should wait the base number of seconds
        let mut expected_calls = 0;
        for _ in 0..10 {
            worker.sleep_ctrl.release().await;
            worker.sleep_ctrl.await_sleep().await;
            let last_sleep = worker.sleep_ctrl.get_last_attempted_sleep().unwrap();
            let expected_sleep_secs = BACKOFF.base_secs;
            assert_eq!(last_sleep.as_secs(), expected_sleep_secs as u64);
            expected_calls += 1;
            worker.assert_num_calls(expected_calls);
        }

        // shutdown the token manager and refresh loop
        worker.shutdown().await;
    }

    #[tokio::test]
    async fn non_network_error() {
        // create the token manager
        let token_mngr = expired_token_mngr();
        token_mngr.set_refresh_token(Box::new(|| Err(refresh_err(false))));

        // run the worker
        let worker = Worker::spawn(token_mngr);

        // sleeps should wait according to the exp backoff
        let mut expected_calls = 0;
        for i in 0..10 {
            worker.sleep_ctrl.release().await;
            worker.sleep_ctrl.await_sleep().await;
            let last_sleep = worker.sleep_ctrl.get_last_attempted_sleep().unwrap();
            let expected_sleep_secs = cooldown::calc(&BACKOFF, i + 1);
            assert_eq!(last_sleep.as_secs(), expected_sleep_secs as u64);
            expected_calls += 1;
            worker.assert_num_calls(expected_calls);
        }

        // shutdown the token manager and refresh loop
        worker.shutdown().await;
    }

    #[tokio::test]
    async fn error_recovery() {
        // create the token manager
        let token_mngr = expired_token_mngr();
        token_mngr.set_refresh_token(Box::new(|| Err(refresh_err(false))));

        // run the worker
        let worker = Worker::spawn(token_mngr);

        // sleeps should wait according to the exp backoff
        let mut expected_calls = 0;
        for i in 0..10 {
            worker.sleep_ctrl.release().await;
            worker.sleep_ctrl.await_sleep().await;
            let last_sleep = worker.sleep_ctrl.get_last_attempted_sleep().unwrap();
            let expected_sleep_secs = cooldown::calc(&BACKOFF, i + 1);
            assert_eq!(last_sleep.as_secs(), expected_sleep_secs as u64);
            expected_calls += 1;
            worker.assert_num_calls(expected_calls);
        }

        worker.token_mngr.set_refresh_token(Box::new(|| Ok(())));

        // all sleeps should wait the base number of seconds after recovery
        worker.sleep_ctrl.release().await;
        for _ in 0..10 {
            worker.sleep_ctrl.release().await;
            worker.sleep_ctrl.await_sleep().await;
            let last_sleep = worker.sleep_ctrl.get_last_attempted_sleep().unwrap();
            let expected_sleep_secs = BACKOFF.base_secs;
            assert_eq!(last_sleep.as_secs(), expected_sleep_secs as u64);
            expected_calls += 1;
            worker.assert_num_calls(expected_calls);
        }

        // shutdown the token manager and refresh loop
        worker.shutdown().await;
    }
}

pub mod calc_refresh_wait {
    use super::*;

    #[tokio::test]
    async fn expired_in_past() {
        let token = Token {
            token: "token".to_string(),
            expires_at: Utc::now() - TimeDelta::minutes(60),
        };
        let token_mngr = MockTokenManager::new(token);

        let refresh_advance = 10 * 60; // 10 minutes
        let cooldown = cooldown::Backoff {
            base_secs: 30,
            growth_factor: 2,
            max_secs: 12 * 60 * 60,
        };

        for i in 0..10 {
            let err_streak = i;
            let actual =
                calc_refresh_wait(&token_mngr, refresh_advance, err_streak, cooldown).await;
            let expected_secs = cooldown::calc(&cooldown, err_streak);
            let expected = Duration::from_secs(expected_secs as u64);
            assert_eq!(expected, actual);
        }
    }

    #[tokio::test]
    async fn expires_less_than_10_minutes() {
        let token = Token {
            token: "token".to_string(),
            expires_at: Utc::now() + TimeDelta::minutes(9),
        };
        let token_mngr = MockTokenManager::new(token);

        let refresh_advance = 10 * 60; // 10 minutes
        let cooldown = cooldown::Backoff {
            base_secs: 30,
            growth_factor: 2,
            max_secs: 12 * 60 * 60,
        };

        for i in 0..10 {
            let err_streak = i;
            let sleep_duration =
                calc_refresh_wait(&token_mngr, refresh_advance, err_streak, cooldown).await;
            let expected_secs = cooldown::calc(&cooldown, err_streak);
            let expected = Duration::from_secs(expected_secs as u64);
            assert_eq!(sleep_duration, expected);
        }
    }

    #[tokio::test]
    async fn expires_more_than_10_minutes() {
        let token = Token {
            token: "token".to_string(),
            expires_at: Utc::now() + TimeDelta::minutes(35),
        };
        let token_mngr = MockTokenManager::new(token);

        let refresh_advance = 10 * 60; // 10 minutes
        let cooldown = cooldown::Backoff {
            base_secs: 30,
            growth_factor: 2,
            max_secs: 12 * 60 * 60,
        };

        // expect to wait until 10 minutes before expiration (25 minutes)
        for i in 0..10 {
            let err_streak = i;
            let actual =
                calc_refresh_wait(&token_mngr, refresh_advance, err_streak, cooldown).await;
            let expected = Duration::from_secs(25 * 60);
            assert!(actual < expected);
            assert!(actual > expected - Duration::from_secs(5));
        }
    }
}
