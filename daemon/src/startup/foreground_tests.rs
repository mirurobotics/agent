// standard crates
use std::pin::pin;
use std::process::Command;
use std::time::Duration;

// internal crates
use crate::startup::foreground::*;

// external crates
use serial_test::serial;

#[tokio::test]
async fn a_signal_that_cannot_be_registered_never_arrives() {
    let sigkill = SignalKind::from_raw(9);
    let mut arrival = pin!(await_signal("SIGKILL", sigkill));
    assert!(futures::poll!(arrival.as_mut()).is_pending());
}

#[tokio::test]
#[serial]
async fn sigint_shuts_the_agent_down() {
    let mut shutdown = pin!(await_shutdown_signal());
    assert!(futures::poll!(shutdown.as_mut()).is_pending());

    let pid = std::process::id().to_string();
    let status = Command::new("kill").args(["-INT", &pid]).status();
    assert!(status.unwrap().success());

    let hang_guard = Duration::from_secs(60);
    tokio::time::timeout(hang_guard, shutdown).await.unwrap();
}
