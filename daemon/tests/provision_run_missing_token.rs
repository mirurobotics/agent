// internal crates
use crate::command_env::CommandEnv;
use miru_daemon::cli::ProvisionArgs;
use miru_daemon::provisioning::provision;
use miru_daemon::shutdown::RunOutcome;

#[path = "test_utils/command_env.rs"]
mod command_env;

#[tokio::test]
async fn run_without_a_token_fails_and_deletes_its_logs() {
    let env = CommandEnv::new("provision").await;
    std::env::remove_var("MIRU_PROVISIONING_TOKEN");
    let args = ProvisionArgs {
        backend_host: Some(env.backend_host.clone()),
        ..Default::default()
    };

    assert_eq!(RunOutcome::Failed, provision::run(&env.layout, args).await);
    assert_eq!(None, env.device_name().await);
    assert_eq!(0, env.log_entries());
}
