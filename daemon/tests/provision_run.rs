// standard crates
use std::{env, fs, path::Path};

// internal crates
use backend_api::models::Device;
use miru_daemon::cli::ProvisionArgs;
use miru_daemon::disk::Layout;
use miru_daemon::filesys::{dirs, files, Dir, PathExt};
use miru_daemon::models;
use miru_daemon::provisioning::{
    check::{EXIT_ERROR, EXIT_PROVISIONED},
    provision,
};

// external crates
use axum::{routing::post, Json, Router};
use tokio::net::TcpListener;

#[tokio::test]
async fn run_provisions_and_deletes_its_logs() {
    let root = tempfile::tempdir().unwrap();
    let log_root = tempfile::tempdir().unwrap();
    let layout = new_layout(&root.path().join("first")).await;
    let args = serve_provision(Device {
        name: "leg".to_string(),
        ..Default::default()
    })
    .await;
    env::set_var("MIRU_PROVISIONING_TOKEN", "token");

    set_system_temp_dir(&log_root.path().join("missing"));
    let code = provision::run(&layout, ProvisionArgs::default()).await;
    assert_eq!(EXIT_ERROR, code, "log dir can't be created");
    assert!(!layout.device().exists());

    set_system_temp_dir(log_root.path());
    let code = provision::run(&layout, args).await;
    assert_eq!(EXIT_PROVISIONED, code);
    let device: models::Device = files::read_json(&layout.device()).await.unwrap();
    assert_eq!("leg", device.name);
    assert_eq!(0, fs::read_dir(log_root.path()).unwrap().count());

    let layout = new_layout(&root.path().join("second")).await;
    let code = provision::run(&layout, ProvisionArgs::default()).await;
    assert_eq!(EXIT_ERROR, code, "logging is already initialized");
    assert!(!layout.device().exists());
}

async fn new_layout(root: &Path) -> Layout {
    let layout = Layout::new(Dir::new(root.to_path_buf()));
    dirs::create_if_absent(&layout.temp_dir()).await.unwrap();
    layout
}

async fn serve_provision(device: Device) -> ProvisionArgs {
    let router = Router::new().route(
        "/agent/v1/devices/provision",
        post(move || async move { Json(device) }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let backend_host = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    ProvisionArgs {
        backend_host: Some(backend_host),
        ..Default::default()
    }
}

fn set_system_temp_dir(dir: &Path) {
    env::set_var("TMPDIR", dir);
    env::set_var("TMP", dir);
}
