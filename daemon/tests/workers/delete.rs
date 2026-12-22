// standard crates
use std::future::{pending, Future};
use std::sync::Arc;
use std::time::Duration;

// internal crates
use crate::mocks::{deleter::MockDeleter, error::SleepController};
use miru_daemon::data_uploads::retention::errors::{EnqueueErr, QueueFullErr};
use miru_daemon::data_uploads::retention::DeleteErr;
use miru_daemon::workers::delete;

// external crates
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

pub mod run {
    use super::*;

    fn sweep_err() -> DeleteErr {
        EnqueueErr::from(QueueFullErr::new("delete", 0, "mock sweep failure")).into()
    }

    #[tokio::test]
    async fn drives_sweep_on_each_tick() {
        let options = delete::Options::default();
        let deleter = MockDeleter::new();
        let sleep_ctrl = Arc::new(SleepController::new());
        let _handle = spawn_worker(&options, &deleter, &sleep_ctrl, pending());

        // the initial sweep runs immediately, before the first sleep
        sleep_ctrl.await_sleep().await;
        assert_eq!(deleter.num_sweep_calls(), 1);
        assert_eq!(
            sleep_ctrl.get_last_attempted_sleep().unwrap(),
            Duration::from_secs(options.sweep_interval_secs as u64)
        );

        // each released sleep drives exactly one more sweep on the fixed cadence
        for i in 0..10 {
            sleep_ctrl.release().await;
            sleep_ctrl.await_sleep().await;
            assert_eq!(deleter.num_sweep_calls(), i + 2);
            assert_eq!(
                sleep_ctrl.get_last_attempted_sleep().unwrap(),
                Duration::from_secs(options.sweep_interval_secs as u64)
            );
        }
    }

    fn spawn_worker(
        options: &delete::Options,
        deleter: &Arc<MockDeleter>,
        sleep_ctrl: &Arc<SleepController>,
        shutdown_signal: impl Future<Output = ()> + Send + 'static,
    ) -> JoinHandle<()> {
        let options = options.clone();
        let deleter = deleter.clone();
        let sleep_ctrl = sleep_ctrl.clone();
        tokio::spawn(async move {
            delete::run(
                &options,
                deleter.as_ref(),
                sleep_ctrl.sleep_fn(),
                Box::pin(shutdown_signal),
            )
            .await;
        })
    }

    #[tokio::test]
    async fn survives_sweep_error_and_continues() {
        let options = delete::Options::default();
        let deleter = MockDeleter::new();
        let sleep_ctrl = Arc::new(SleepController::new());
        let handle = spawn_worker(&options, &deleter, &sleep_ctrl, pending());

        sleep_ctrl.await_sleep().await;
        assert_eq!(deleter.num_sweep_calls(), 1);

        // sweep() failures are logged and ignored; the loop keeps driving sweeps
        deleter.set_sweep(|| Err(sweep_err()));
        for i in 0..5 {
            sleep_ctrl.release().await;
            sleep_ctrl.await_sleep().await;
            assert_eq!(deleter.num_sweep_calls(), i + 2);
        }
        assert!(
            !handle.is_finished(),
            "worker must keep running through sweep() errors"
        );

        // and keeps driving sweeps once sweep() succeeds again
        deleter.set_sweep(|| Ok(()));
        for i in 0..5 {
            sleep_ctrl.release().await;
            sleep_ctrl.await_sleep().await;
            assert_eq!(deleter.num_sweep_calls(), i + 7);
        }
        assert!(!handle.is_finished());
    }

    #[tokio::test]
    async fn shuts_down_cleanly() {
        let options = delete::Options::default();
        let deleter = MockDeleter::new();
        let sleep_ctrl = Arc::new(SleepController::new());

        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let shutdown_signal = async move {
            let _ = shutdown_rx.await;
        };
        let handle = spawn_worker(&options, &deleter, &sleep_ctrl, shutdown_signal);

        // the initial sweep ran and the worker is parked in its first sleep
        sleep_ctrl.await_sleep().await;
        let pre_shutdown_calls = deleter.num_sweep_calls();
        assert_eq!(pre_shutdown_calls, 1);

        // fire the shutdown; the worker completes without sweeping again
        shutdown_tx.send(()).unwrap();
        handle.await.unwrap();
        assert_eq!(deleter.num_sweep_calls(), pre_shutdown_calls);
    }
}
