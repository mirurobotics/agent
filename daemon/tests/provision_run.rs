// internal crates
use crate::command_env::{set_system_temp_dir, CommandEnv};
use miru_daemon::cli::ProvisionArgs;
use miru_daemon::provisioning::provision;
use miru_daemon::shutdown::RunOutcome;

#[path = "test_utils/command_env.rs"]
mod command_env;

#[tokio::test]
async fn run_provisions_and_deletes_its_logs() {
    let env = CommandEnv::new("provision").await;

    set_system_temp_dir(&env.log_root.path().join("missing"));
    let outcome = provision::run(&env.layout, new_args(&env)).await;
    assert_eq!(RunOutcome::Failed, outcome, "log dir can't be created");
    assert_eq!(None, env.device_name().await);

    set_system_temp_dir(env.log_root.path());
    let outcome = provision::run(&env.layout, new_args(&env)).await;
    assert_eq!(RunOutcome::Completed, outcome);
    assert_eq!(Some("leg".to_string()), env.device_name().await);
    assert_eq!(0, env.log_entries());

    let env = CommandEnv::new("provision").await;
    let outcome = provision::run(&env.layout, new_args(&env)).await;
    assert_eq!(RunOutcome::Failed, outcome, "logging is already set up");
    assert_eq!(None, env.device_name().await);
    assert_eq!(0, env.log_entries());
}

fn new_args(env: &CommandEnv) -> ProvisionArgs {
    ProvisionArgs {
        backend_host: Some(env.backend_host.clone()),
        device_name: Some("leg".to_string()),
        ..Default::default()
    }
}
