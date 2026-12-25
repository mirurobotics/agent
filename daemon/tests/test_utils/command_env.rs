// standard crates
use std::{env, fs, path::Path};

// internal crates
use backend_api::models::Device;
use miru_daemon::disk::Layout;
use miru_daemon::filesys::{dirs, files, Dir};
use miru_daemon::models;

// external crates
use axum::http::{header::AUTHORIZATION, HeaderMap, StatusCode};
use axum::{routing::post, Json, Router};
use serde_json::Value;
use tempfile::TempDir;
use tokio::net::TcpListener;

pub struct CommandEnv {
    pub layout: Layout,
    pub log_root: TempDir,
    pub backend_host: String,
    _data_root: TempDir,
}

impl CommandEnv {
    pub async fn new(command: &str) -> Self {
        let data_root = tempfile::tempdir().unwrap();
        let log_root = tempfile::tempdir().unwrap();
        let layout = Layout::new(Dir::new(data_root.path().to_path_buf()));
        dirs::create_if_absent(&layout.temp_dir()).await.unwrap();
        set_system_temp_dir(log_root.path());
        env::set_var("MIRU_PROVISIONING_TOKEN", "test-token");

        let url = format!("/agent/v1/devices/{command}");
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let backend_host = listener.local_addr().unwrap().to_string();
        let router = Router::new().route(&url, post(respond_with_device));
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        Self {
            layout,
            log_root,
            backend_host,
            _data_root: data_root,
        }
    }

    pub async fn device_name(&self) -> Option<String> {
        let device = files::read_json::<models::Device>(&self.layout.device()).await;
        device.ok().map(|device| device.name)
    }

    pub fn log_entries(&self) -> usize {
        fs::read_dir(self.log_root.path()).unwrap().count()
    }
}

pub fn set_system_temp_dir(dir: &Path) {
    env::set_var("TMPDIR", dir);
    env::set_var("TMP", dir);
}

async fn respond_with_device(headers: HeaderMap, body: String) -> Result<Json<Device>, StatusCode> {
    if headers.get(AUTHORIZATION).unwrap() != "Bearer test-token" {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let request: Value = serde_json::from_str(&body).unwrap();
    Ok(Json(Device {
        name: request["name"].as_str().unwrap_or("existing").to_string(),
        ..Default::default()
    }))
}
