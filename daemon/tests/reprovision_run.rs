// internal crates
use crate::command_env::CommandEnv;
use miru_daemon::cli::ReprovisionArgs;
use miru_daemon::provisioning::reprovision;
use miru_daemon::shutdown::RunOutcome;

#[path = "test_utils/command_env.rs"]
mod command_env;

#[tokio::test]
async fn run_reprovisions_and_deletes_its_logs() {
    let env = CommandEnv::new("reprovision").await;
    let args = ReprovisionArgs {
        backend_host: Some(env.backend_host.clone()),
        ..Default::default()
    };

    let outcome = reprovision::run(&env.layout, args).await;

    assert_eq!(RunOutcome::Completed, outcome);
    assert_eq!(Some("existing".to_string()), env.device_name().await);
    assert_eq!(0, env.log_entries());
}
