// internal crates
use crate::command_env::CommandEnv;
use crate::current_user::current_user_name;
use miru_daemon::cli::{Args, ReprovisionArgs};
use miru_daemon::logs;
use miru_daemon::startup;

#[path = "test_utils/command_env.rs"]
mod command_env;
#[path = "test_utils/current_user.rs"]
mod current_user;

#[tokio::test]
async fn reprovisions_the_device() {
    let env = CommandEnv::new("reprovision").await;
    let user = current_user_name();
    let command_args = ReprovisionArgs {
        backend_host: Some(env.backend_host.clone()),
        ..Default::default()
    };
    let args = Args {
        reprovision_args: Some(command_args),
        ..Default::default()
    };
    let layout = env.layout.clone();

    let command = move || startup::run(args, &user, &layout, logs::Options::default());
    let exit_code = tokio::task::spawn_blocking(command).await.unwrap();

    assert_eq!(0, exit_code);
    assert_eq!(Some("existing".to_string()), env.device_name().await);
    assert_eq!(0, env.log_entries());
}
