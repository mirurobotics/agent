// standard crates
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use std::time::Duration;

// internal crates
use miru_daemon::shutdown::RunOutcome;
use miru_daemon::startup::run_to_exit_code;

// external crates
use tokio::sync::oneshot;

#[test]
fn run_to_exit_code_maps_each_outcome() {
    for (outcome, exit_code) in [(RunOutcome::Completed, 0), (RunOutcome::Failed, 1)] {
        assert_eq!(exit_code, run_to_exit_code(async move { outcome }));
    }
}

#[test]
fn completed_command_waits_for_blocking_task() {
    let is_finished = Arc::new(AtomicBool::new(false));
    let (report_started, started) = oneshot::channel();
    let flag = is_finished.clone();
    let command = async move {
        tokio::task::spawn_blocking(move || {
            report_started.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(200));
            flag.store(true, Ordering::SeqCst);
        });
        started.await.unwrap();
        RunOutcome::Completed
    };

    assert_eq!(0, run_to_exit_code(command));
    assert!(is_finished.load(Ordering::SeqCst));
}

#[test]
fn failed_command_does_not_wait_for_blocking_task() {
    let (release, held) = mpsc::channel::<()>();
    let (report_started, started) = oneshot::channel();
    let command = async move {
        tokio::task::spawn_blocking(move || {
            report_started.send(()).unwrap();
            let _ = held.recv();
        });
        started.await.unwrap();
        RunOutcome::Failed
    };

    let (report_exit, exit) = mpsc::channel();
    std::thread::spawn(move || report_exit.send(run_to_exit_code(command)));

    assert_eq!(Ok(1), exit.recv_timeout(Duration::from_secs(30)));
    drop(release);
}
