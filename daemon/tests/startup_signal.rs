#![cfg(unix)]

// standard crates
use std::process::Command;
use std::time::Duration;

// internal crates
use miru_daemon::disk::Layout;
use miru_daemon::filesys::Dir;
use miru_daemon::logs;
use miru_daemon::startup;

// external crates
use tokio::signal::unix::{signal, SignalKind};

#[tokio::test]
async fn sigterm_stops_the_agent_cleanly() {
    let root = tempfile::tempdir().unwrap();
    let layout = Layout::new(Dir::new(root.path().join("state")));
    let log_options = logs::Options {
        stdout: false,
        log_dir: root.path().join("logs"),
        ..Default::default()
    };
    let _survives_early_sigterm = signal(SignalKind::terminate()).unwrap();

    let agent = move || startup::run_agent(true, &layout, log_options);
    let agent = tokio::task::spawn_blocking(agent);
    let send_until_stopped = async {
        while !agent.is_finished() {
            send_sigterm_to_self();
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(60), send_until_stopped)
        .await
        .unwrap();

    assert_eq!(0, agent.await.unwrap());
}

fn send_sigterm_to_self() {
    let pid = std::process::id().to_string();
    let status = Command::new("kill").args(["-TERM", &pid]).status();
    assert!(status.unwrap().success());
}
