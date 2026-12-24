// standard crates
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

// internal crates
use crate::test_utils::{calibrations::report, filesys::dirs as test_dirs};
use miru_daemon::app::state::{AppState, SpawnedAppState};
use miru_daemon::authn::{Token, TokenManagerExt};
use miru_daemon::calibrations::Filter;
use miru_daemon::data_uploads::retention::DeleterExt;
use miru_daemon::data_uploads::scan::ScannerExt;
use miru_daemon::data_uploads::upload::UploaderExt;
use miru_daemon::deploy::fsm;
use miru_daemon::disk::{Capacities, DiskErr, Layout};
use miru_daemon::filesys::{dirs, files, Dir, FileSysErr, PathExt, WriteOptions};
use miru_daemon::http;
use miru_daemon::models::{self, Device, DeviceStatus};
use miru_daemon::server::ServerErr;
use miru_daemon::sync::SyncerExt;

// external crates
use chrono::Utc;

type Workers = Pin<Box<dyn Future<Output = ()> + Send>>;

struct TestEnv {
    _dir: test_dirs::TempDir,
    layout: Layout,
}

impl TestEnv {
    async fn valid() -> Self {
        let env = Self::new();
        env.write_keys().await;
        env.write_device(&Device::default()).await;
        env
    }

    fn new() -> Self {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        Self { _dir: dir, layout }
    }

    async fn write_keys(&self) {
        self.write_private_key().await;
        self.write_public_key().await;
    }

    async fn write_private_key(&self) {
        files::write_string(
            &self.layout.auth().private_key(),
            "test",
            WriteOptions::default(),
        )
        .await
        .unwrap();
    }

    async fn write_public_key(&self) {
        files::write_string(
            &self.layout.auth().public_key(),
            "test",
            WriteOptions::default(),
        )
        .await
        .unwrap();
    }

    async fn write_device(&self, device: &Device) {
        files::write_json(
            &self.layout.device(),
            device,
            WriteOptions::OVERWRITE_NONATOMIC,
        )
        .await
        .unwrap();
    }

    async fn init(&self) -> Result<SpawnedAppState<Workers>, ServerErr> {
        let spawned = AppState::init(
            &self.layout,
            Capacities::default(),
            Arc::new(http::Client::new("doesntmatter").unwrap()),
            fsm::RetryPolicy::default(),
        )
        .await?;
        Ok(SpawnedAppState {
            state: spawned.state,
            workers: Box::pin(spawned.workers),
        })
    }

    async fn assert_storage_shut_down(&self) {
        let device = files::read_json::<Device>(&self.layout.device())
            .await
            .unwrap();
        assert_eq!(
            device.status,
            DeviceStatus::Offline,
            "storage shutdown should set the online device offline",
        );
    }
}

async fn set_device_online(state: &AppState) {
    state
        .storage
        .device
        .patch(models::device::Updates::connected())
        .await
        .unwrap();
}

#[path = "state_init.rs"]
pub mod init;

#[path = "state_shutdown.rs"]
pub mod shutdown;
