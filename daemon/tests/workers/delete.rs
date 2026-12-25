// standard crates
use std::sync::Arc;
use std::time::Duration;

// internal crates
use crate::mocks::deleter::MockDeleter;
use crate::test_utils::worker::WorkerHarness;
use miru_daemon::data_uploads::retention::errors::{EnqueueErr, QueueFullErr};
use miru_daemon::data_uploads::retention::DeleteErr;
use miru_daemon::workers::delete;

pub mod run {
    use super::*;

    #[tokio::test]
    async fn drives_sweep_on_each_tick() {
        let options = delete::Options::default();
        let deleter = MockDeleter::new();
        let worker = spawn_worker(&options, &deleter);

        worker.sleep.await_sleep().await;
        assert_eq!(deleter.num_sweep_calls(), 1);
        assert_eq!(
            worker.sleep.get_last_attempted_sleep().unwrap(),
            Duration::from_secs(options.sweep_interval_secs as u64)
        );

        for i in 0..10 {
            worker.sleep.release().await;
            worker.sleep.await_sleep().await;
            assert_eq!(deleter.num_sweep_calls(), i + 2);
            assert_eq!(
                worker.sleep.get_last_attempted_sleep().unwrap(),
                Duration::from_secs(options.sweep_interval_secs as u64)
            );
        }
    }

    #[tokio::test]
    async fn survives_sweep_error_and_continues() {
        let options = delete::Options::default();
        let deleter = MockDeleter::new();
        let worker = spawn_worker(&options, &deleter);

        worker.sleep.await_sleep().await;
        assert_eq!(deleter.num_sweep_calls(), 1);

        deleter.set_sweep(|| Err(sweep_err()));
        for i in 0..5 {
            worker.sleep.release().await;
            worker.sleep.await_sleep().await;
            assert_eq!(deleter.num_sweep_calls(), i + 2);
        }
        assert!(
            !worker.handle.is_finished(),
            "worker must keep running through sweep() errors"
        );

        deleter.set_sweep(|| Ok(()));
        for i in 0..5 {
            worker.sleep.release().await;
            worker.sleep.await_sleep().await;
            assert_eq!(deleter.num_sweep_calls(), i + 7);
        }
        assert!(!worker.handle.is_finished());
    }

    #[tokio::test]
    async fn survives_a_failed_first_sweep() {
        let deleter = MockDeleter::new();
        deleter.set_sweep(|| Err(sweep_err()));
        let worker = spawn_worker(&delete::Options::default(), &deleter);

        worker.sleep.await_sleep().await;
        worker.sleep.release().await;
        worker.sleep.await_sleep().await;

        assert_eq!(deleter.num_sweep_calls(), 2);
    }

    #[tokio::test]
    async fn shuts_down_cleanly() {
        let options = delete::Options::default();
        let deleter = MockDeleter::new();
        let worker = spawn_worker(&options, &deleter);

        worker.sleep.await_sleep().await;
        let pre_shutdown_calls = deleter.num_sweep_calls();
        assert_eq!(pre_shutdown_calls, 1);

        worker.shutdown().await;
        assert_eq!(deleter.num_sweep_calls(), pre_shutdown_calls);
    }

    fn spawn_worker(options: &delete::Options, deleter: &Arc<MockDeleter>) -> WorkerHarness {
        let options = options.clone();
        let deleter = deleter.clone();
        WorkerHarness::spawn(|sleep, shutdown_signal| async move {
            delete::run(
                &options,
                deleter.as_ref(),
                sleep.sleep_fn(),
                Box::pin(shutdown_signal),
            )
            .await;
        })
    }

    fn sweep_err() -> DeleteErr {
        EnqueueErr::from(QueueFullErr::new("delete", 0, "mock sweep failure")).into()
    }
}
