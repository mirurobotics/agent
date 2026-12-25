// standard crates
use std::env;

// internal crates
use miru_daemon::cli::ProvisionArgs;
use miru_daemon::disk::Layout;
use miru_daemon::filesys::{Dir, PathExt};
use miru_daemon::provisioning::{check::EXIT_ERROR, provision};

#[tokio::test]
async fn run_fails_without_a_token() {
    let root = tempfile::tempdir().unwrap();
    let layout = Layout::new(Dir::new(root.path().join("state")));
    env::set_var("TMPDIR", root.path());
    env::set_var("TMP", root.path());
    env::remove_var("MIRU_PROVISIONING_TOKEN");

    let code = provision::run(&layout, ProvisionArgs::default()).await;

    assert_eq!(EXIT_ERROR, code);
    assert!(!layout.device().exists());
}
