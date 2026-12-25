// standard crates
use std::sync::Arc;
use std::time::Duration;

// internal crates
use crate::mocks::scanner::MockScanner;
use crate::test_utils::worker::WorkerHarness;
use miru_daemon::data_uploads::scan::errors::InternalError;
use miru_daemon::data_uploads::scan::ScanErr;
use miru_daemon::trace;
use miru_daemon::workers::scan;

pub mod run {
    use super::*;

    #[tokio::test]
    async fn drives_scan_on_each_tick() {
        let options = scan::Options::default();
        let scanner = Arc::new(MockScanner::default());
        let worker = spawn_worker(&options, &scanner);

        worker.sleep.await_sleep().await;
        assert_eq!(scanner.num_scan_calls(), 1);
        assert_eq!(
            worker.sleep.get_last_attempted_sleep().unwrap(),
            Duration::from_secs(options.scan_interval_secs as u64)
        );

        for i in 0..10 {
            worker.sleep.release().await;
            worker.sleep.await_sleep().await;
            assert_eq!(scanner.num_scan_calls(), i + 2);
            assert_eq!(
                worker.sleep.get_last_attempted_sleep().unwrap(),
                Duration::from_secs(options.scan_interval_secs as u64)
            );
        }
    }

    #[tokio::test]
    async fn survives_scan_error_and_continues() {
        let options = scan::Options::default();
        let scanner = Arc::new(MockScanner::default());
        let worker = spawn_worker(&options, &scanner);

        worker.sleep.await_sleep().await;
        assert_eq!(scanner.num_scan_calls(), 1);

        scanner.set_scan(|| Err(scan_err()));
        for i in 0..5 {
            worker.sleep.release().await;
            worker.sleep.await_sleep().await;
            assert_eq!(scanner.num_scan_calls(), i + 2);
        }
        assert!(
            !worker.handle.is_finished(),
            "worker must keep running through scan() errors"
        );

        scanner.set_scan(|| Ok(()));
        for i in 0..5 {
            worker.sleep.release().await;
            worker.sleep.await_sleep().await;
            assert_eq!(scanner.num_scan_calls(), i + 7);
        }
        assert!(!worker.handle.is_finished());
    }

    #[tokio::test]
    async fn survives_a_failed_first_scan() {
        let scanner = Arc::new(MockScanner::default());
        scanner.set_scan(|| Err(scan_err()));
        let worker = spawn_worker(&scan::Options::default(), &scanner);

        worker.sleep.await_sleep().await;
        worker.sleep.release().await;
        worker.sleep.await_sleep().await;

        assert_eq!(scanner.num_scan_calls(), 2);
    }

    #[tokio::test]
    async fn shuts_down_cleanly() {
        let options = scan::Options::default();
        let scanner = Arc::new(MockScanner::default());
        let worker = spawn_worker(&options, &scanner);

        worker.sleep.await_sleep().await;
        let pre_shutdown_calls = scanner.num_scan_calls();
        assert_eq!(pre_shutdown_calls, 1);

        worker.shutdown().await;
        assert_eq!(scanner.num_scan_calls(), pre_shutdown_calls);
    }

    fn spawn_worker(options: &scan::Options, scanner: &Arc<MockScanner>) -> WorkerHarness {
        let options = options.clone();
        let scanner = scanner.clone();
        WorkerHarness::spawn(|sleep, shutdown_signal| async move {
            scan::run(
                &options,
                scanner.as_ref(),
                sleep.sleep_fn(),
                Box::pin(shutdown_signal),
            )
            .await;
        })
    }

    fn scan_err() -> ScanErr {
        ScanErr::InternalError(InternalError {
            message: "mock scan failure".to_string(),
            trace: trace!(),
        })
    }
}
