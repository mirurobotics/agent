// internal crates
use crate::command_env::CommandEnv;
use crate::current_user::current_user_name;
use miru_daemon::cli::{Args, ProvisionArgs};
use miru_daemon::logs;
use miru_daemon::startup;

#[path = "test_utils/command_env.rs"]
mod command_env;
#[path = "test_utils/current_user.rs"]
mod current_user;

#[tokio::test]
async fn provisions_the_device() {
    let env = CommandEnv::new("provision").await;
    let user = current_user_name();
    let command_args = ProvisionArgs {
        backend_host: Some(env.backend_host.clone()),
        device_name: Some("leg".to_string()),
        ..Default::default()
    };
    let args = Args {
        provision_args: Some(command_args),
        ..Default::default()
    };
    let layout = env.layout.clone();

    let command = move || startup::run(args, &user, &layout, logs::Options::default());
    let exit_code = tokio::task::spawn_blocking(command).await.unwrap();

    assert_eq!(0, exit_code);
    assert_eq!(Some("leg".to_string()), env.device_name().await);
    assert_eq!(0, env.log_entries());
}
