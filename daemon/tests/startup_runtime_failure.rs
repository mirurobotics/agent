#![cfg(unix)]

// standard crates
use std::{env, process::Command};

// internal crates
use miru_daemon::shutdown::RunOutcome;
use miru_daemon::startup::run_to_exit_code;

const CHILD_ENV_VAR: &str = "MIRU_TEST_STARTUP_RUNTIME_FAILURE_CHILD";
const RUN_WITH_FOUR_OPEN_FILES: &str = "ulimit -n 4; exec \"$0\"";

#[test]
fn exits_1_when_the_runtime_cannot_be_built() {
    if env::var_os(CHILD_ENV_VAR).is_some() {
        run_to_exit_code(async { RunOutcome::Completed });
        return;
    }

    let output = Command::new("sh")
        .args(["-c", RUN_WITH_FOUR_OPEN_FILES])
        .arg(env::current_exe().unwrap())
        .env(CHILD_ENV_VAR, "1")
        .output()
        .unwrap();

    assert_eq!(Some(1), output.status.code(), "{output:?}");
}
