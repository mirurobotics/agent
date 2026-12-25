// standard crates
use std::{fs, path::Path};

// internal crates
use crate::command_env::CommandEnv;
use miru_daemon::cli::ReprovisionArgs;
use miru_daemon::provisioning::reprovision;
use miru_daemon::shutdown::RunOutcome;

#[path = "test_utils/command_env.rs"]
mod command_env;

#[tokio::test]
async fn run_succeeds_when_its_logs_cannot_be_deleted() {
    let env = CommandEnv::new("reprovision").await;
    let args = ReprovisionArgs {
        backend_host: Some(env.backend_host.clone()),
        ..Default::default()
    };

    let running = reprovision::run(&env.layout, args);
    let replace_logs_while_running = async { replace_log_dir_with_file(env.log_root.path()) };
    let outcome = tokio::join!(running, replace_logs_while_running).0;

    assert_eq!(RunOutcome::Completed, outcome);
    assert_eq!(Some("existing".to_string()), env.device_name().await);
    assert_eq!(1, env.log_entries());
}

fn replace_log_dir_with_file(log_root: &Path) {
    let log_dir = fs::read_dir(log_root).unwrap().next().unwrap().unwrap();
    fs::remove_dir_all(log_dir.path()).unwrap();
    fs::write(log_dir.path(), "not a dir").unwrap();
}
