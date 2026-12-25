#![cfg(unix)]

// standard crates
use std::{fs, path::Path, process::Command, thread, time::Duration};

// internal crates
use miru_daemon::disk::Layout;
use miru_daemon::filesys::Dir;
use miru_daemon::logs;
use miru_daemon::startup;

// external crates
use tokio::signal::unix::{signal, SignalKind};

const HANG_GUARD: Duration = Duration::from_secs(60);

#[tokio::test]
async fn agent_runs_until_sigterm() {
    std::env::remove_var("RUST_LOG");
    let root = tempfile::tempdir().unwrap();
    let layout = Layout::new(Dir::new(root.path().join("state")));
    let log_dir = root.path().join("logs");
    let log_options = logs::Options {
        stdout: false,
        log_dir: log_dir.clone(),
        ..Default::default()
    };
    let _keeps_test_alive = signal(SignalKind::terminate()).unwrap();

    let agent = thread::spawn(move || startup::run_in_foreground(&layout, log_options));
    let is_waiting = || read_logs(&log_dir).contains("waiting for provisioning");
    poll_until(is_waiting).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!agent.is_finished(), "agent stopped before SIGTERM");

    send_sigterm_to_self();
    poll_until(|| agent.is_finished()).await;
    assert_eq!(0, agent.join().unwrap());
}

async fn poll_until(is_done: impl Fn() -> bool) {
    let poll = async {
        while !is_done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(HANG_GUARD, poll).await.unwrap();
}

fn read_logs(dir: &Path) -> String {
    let entries = fs::read_dir(dir).into_iter().flatten();
    entries
        .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect()
}

fn send_sigterm_to_self() {
    let pid = std::process::id().to_string();
    let status = Command::new("kill").args(["-TERM", &pid]).status();
    assert!(status.unwrap().success());
}
