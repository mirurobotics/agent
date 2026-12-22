// standard crates
use std::future::{pending, Future};
use std::sync::Arc;
use std::time::Duration;

// internal crates
use crate::mocks::{error::SleepController, scanner::MockScanner};
use miru_daemon::data_uploads::scan::errors::InternalError;
use miru_daemon::data_uploads::scan::ScanErr;
use miru_daemon::trace;
use miru_daemon::workers::scan;

// external crates
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

pub mod run {
    use super::*;

    fn scan_err() -> ScanErr {
        ScanErr::InternalError(InternalError {
            message: "mock scan failure".to_string(),
            trace: trace!(),
        })
    }

    #[tokio::test]
    async fn drives_scan_on_each_tick() {
        let options = scan::Options::default();
        let scanner = Arc::new(MockScanner::default());
        let sleep_ctrl = Arc::new(SleepController::new());
        let _handle = spawn_worker(&options, &scanner, &sleep_ctrl, pending());

        // the initial scan runs immediately, before the first sleep
        sleep_ctrl.await_sleep().await;
        assert_eq!(scanner.num_scan_calls(), 1);
        assert_eq!(
            sleep_ctrl.get_last_attempted_sleep().unwrap(),
            Duration::from_secs(options.scan_interval_secs as u64)
        );

        // each released sleep drives exactly one more scan on the fixed cadence
        for i in 0..10 {
            sleep_ctrl.release().await;
            sleep_ctrl.await_sleep().await;
            assert_eq!(scanner.num_scan_calls(), i + 2);
            assert_eq!(
                sleep_ctrl.get_last_attempted_sleep().unwrap(),
                Duration::from_secs(options.scan_interval_secs as u64)
            );
        }
    }

    fn spawn_worker(
        options: &scan::Options,
        scanner: &Arc<MockScanner>,
        sleep_ctrl: &Arc<SleepController>,
        shutdown_signal: impl Future<Output = ()> + Send + 'static,
    ) -> JoinHandle<()> {
        let options = options.clone();
        let scanner = scanner.clone();
        let sleep_ctrl = sleep_ctrl.clone();
        tokio::spawn(async move {
            scan::run(
                &options,
                scanner.as_ref(),
                sleep_ctrl.sleep_fn(),
                Box::pin(shutdown_signal),
            )
            .await;
        })
    }

    #[tokio::test]
    async fn survives_scan_error_and_continues() {
        let options = scan::Options::default();
        let scanner = Arc::new(MockScanner::default());
        let sleep_ctrl = Arc::new(SleepController::new());
        let handle = spawn_worker(&options, &scanner, &sleep_ctrl, pending());

        sleep_ctrl.await_sleep().await;
        assert_eq!(scanner.num_scan_calls(), 1);

        // scan() failures are logged and ignored; the loop keeps driving scans
        scanner.set_scan(|| Err(scan_err()));
        for i in 0..5 {
            sleep_ctrl.release().await;
            sleep_ctrl.await_sleep().await;
            assert_eq!(scanner.num_scan_calls(), i + 2);
        }
        assert!(
            !handle.is_finished(),
            "worker must keep running through scan() errors"
        );

        // and keeps driving scans once scan() succeeds again
        scanner.set_scan(|| Ok(()));
        for i in 0..5 {
            sleep_ctrl.release().await;
            sleep_ctrl.await_sleep().await;
            assert_eq!(scanner.num_scan_calls(), i + 7);
        }
        assert!(!handle.is_finished());
    }

    #[tokio::test]
    async fn shuts_down_cleanly() {
        let options = scan::Options::default();
        let scanner = Arc::new(MockScanner::default());
        let sleep_ctrl = Arc::new(SleepController::new());

        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let shutdown_signal = async move {
            let _ = shutdown_rx.await;
        };
        let handle = spawn_worker(&options, &scanner, &sleep_ctrl, shutdown_signal);

        // the initial scan ran and the worker is parked in its first sleep
        sleep_ctrl.await_sleep().await;
        let pre_shutdown_calls = scanner.num_scan_calls();
        assert_eq!(pre_shutdown_calls, 1);

        // fire the shutdown; the worker completes without scanning again
        shutdown_tx.send(()).unwrap();
        handle.await.unwrap();
        assert_eq!(scanner.num_scan_calls(), pre_shutdown_calls);
    }
}
