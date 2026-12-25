// standard crates
use std::{env, fs, path::Path};

// internal crates
use backend_api::models::Device;
use miru_daemon::cli::ReprovisionArgs;
use miru_daemon::disk::Layout;
use miru_daemon::filesys::{dirs, files, Dir};
use miru_daemon::models;
use miru_daemon::provisioning::{check::EXIT_PROVISIONED, reprovision};

// external crates
use axum::{routing::post, Json, Router};
use tokio::net::TcpListener;

fn replace_log_dir_with_file(log_root: &Path) {
    let log_dir = fs::read_dir(log_root).unwrap().next().unwrap().unwrap();
    fs::remove_dir_all(log_dir.path()).unwrap();
    fs::write(log_dir.path(), "not a dir").unwrap();
}

#[tokio::test]
async fn run_succeeds_when_its_logs_cannot_be_deleted() {
    let root = tempfile::tempdir().unwrap();
    let log_root = tempfile::tempdir().unwrap();
    let layout = Layout::new(Dir::new(root.path().to_path_buf()));
    dirs::create_if_absent(&layout.temp_dir()).await.unwrap();
    env::set_var("TMPDIR", log_root.path());
    env::set_var("TMP", log_root.path());
    env::set_var("MIRU_PROVISIONING_TOKEN", "token");

    let served_log_root = log_root.path().to_path_buf();
    let respond = move || async move {
        replace_log_dir_with_file(&served_log_root);
        Json(Device {
            name: "leg".to_string(),
            ..Default::default()
        })
    };
    let router = Router::new().route("/agent/v1/devices/reprovision", post(respond));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let args = ReprovisionArgs {
        backend_host: Some(listener.local_addr().unwrap().to_string()),
        ..Default::default()
    };
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    let code = reprovision::run(&layout, args).await;

    assert_eq!(EXIT_PROVISIONED, code);
    let device: models::Device = files::read_json(&layout.device()).await.unwrap();
    assert_eq!("leg", device.name);
}
