// standard crates
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

// internal crates
use crate::test_utils::{calibrations::report, filesys::dirs as test_dirs};
use miru_daemon::app::state::AppState;
use miru_daemon::authn::{Token, TokenManagerExt};
use miru_daemon::calibrations::Filter;
use miru_daemon::data_uploads::retention::DeleterExt;
use miru_daemon::data_uploads::scan::ScannerExt;
use miru_daemon::data_uploads::upload::UploaderExt;
use miru_daemon::deploy::fsm;
use miru_daemon::disk::{Capacities, DiskErr, Layout};
use miru_daemon::filesys::{dirs, files, Dir, FileSysErr, PathExt, WriteOptions};
use miru_daemon::http;
use miru_daemon::logs;
use miru_daemon::models::{self, Device, DeviceStatus};
use miru_daemon::server::ServerErr;
use miru_daemon::sync::SyncerExt;

// external crates
use chrono::Utc;
use tokio::time::Duration;

// Outer wall-clock net around join handles in each test. Purely hang
// protection -- its value is NOT part of the verified behavior. It
// must absorb coverage-instrumented, loaded-machine runs, so keep it
// generous; on success it never elapses and costs nothing.
const HANG_GUARD: Duration = Duration::from_secs(60);

type ShutdownHandle = Pin<Box<dyn Future<Output = ()> + Send>>;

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

    async fn init(&self) -> Result<(AppState, ShutdownHandle), ServerErr> {
        let (state, handle) = AppState::init(
            &self.layout,
            Capacities::default(),
            Arc::new(http::Client::new("doesntmatter").unwrap()),
            fsm::RetryPolicy::default(),
        )
        .await?;
        Ok((state, Box::pin(handle)))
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

pub mod init;

pub mod shutdown {
    use super::*;

    #[tokio::test]
    async fn success_device_offline() {
        let env = TestEnv::valid().await;

        let (state, state_handle) = env.init().await.unwrap();
        state.shutdown().await.unwrap();
        state_handle.await;
    }

    #[tokio::test]
    async fn success_device_online() {
        let log_tmp = test_dirs::temp("miru-logs").unwrap();
        let _ = logs::init(logs::Options {
            stdout: true,
            log_level: logs::LogLevel::Info,
            log_dir: log_tmp.path().clone(),
        });

        let env = TestEnv::valid().await;

        let before_shutdown = Utc::now();
        let (state, state_handle) = env.init().await.unwrap();

        set_device_online(&state).await;

        state.shutdown().await.unwrap();
        state_handle.await;

        let device_file = env.layout.device();
        let device = files::read_json::<Device>(&device_file).await.unwrap();
        assert_eq!(device.status, DeviceStatus::Offline);
        assert!(device.last_disconnected_at >= before_shutdown);
        assert!(device.last_disconnected_at <= Utc::now());
    }

    #[tokio::test]
    async fn scanner_shutdown_error_does_not_abort_teardown() {
        let env = TestEnv::valid().await;
        let (state, state_handle) = env.init().await.unwrap();

        set_device_online(&state).await;

        state.scanner.shutdown().await.unwrap();

        let err = state.shutdown().await.expect_err("scanner error surfaces");
        assert!(matches!(err, ServerErr::ScanErr(_)));
        state_handle.await;

        env.assert_storage_shut_down().await;
    }

    #[tokio::test]
    async fn cal_uploader_shutdown_err_does_not_abort_teardown() {
        let env = TestEnv::valid().await;
        let (state, state_handle) = env.init().await.unwrap();

        set_device_online(&state).await;

        state.cal_uploader.shutdown().await.unwrap();

        let err = state
            .shutdown()
            .await
            .expect_err("calibration uploader error surfaces");
        assert!(matches!(err, ServerErr::CalibrationsErr(_)));
        state_handle.await;

        env.assert_storage_shut_down().await;
    }

    #[tokio::test]
    async fn latest_cals_shutdown_error_does_not_abort_teardown() {
        let env = TestEnv::valid().await;
        let (state, state_handle) = env.init().await.unwrap();

        set_device_online(&state).await;

        state.latest_cals.shutdown().await.unwrap();

        let err = state
            .shutdown()
            .await
            .expect_err("latest store error surfaces");
        assert!(matches!(err, ServerErr::CalibrationsErr(_)));
        state_handle.await;

        env.assert_storage_shut_down().await;
    }

    #[tokio::test]
    async fn uploader_shutdown_error_does_not_abort_teardown() {
        let env = TestEnv::valid().await;
        let (state, state_handle) = env.init().await.unwrap();

        set_device_online(&state).await;

        state.uploader.shutdown().await.unwrap();

        let err = state.shutdown().await.expect_err("uploader error surfaces");
        assert!(matches!(err, ServerErr::UploadErr(_)));
        state_handle.await;

        env.assert_storage_shut_down().await;
    }

    #[tokio::test]
    async fn syncer_shutdown_error_does_not_abort_teardown() {
        let env = TestEnv::valid().await;
        let (state, state_handle) = env.init().await.unwrap();

        set_device_online(&state).await;

        state.syncer.shutdown().await.unwrap();

        let err = state.shutdown().await.expect_err("syncer error surfaces");
        assert!(matches!(err, ServerErr::SyncErr(_)));
        state_handle.await;

        env.assert_storage_shut_down().await;
    }

    #[tokio::test]
    async fn event_hub_shutdown_error_does_not_abort_teardown() {
        let env = TestEnv::valid().await;
        let (state, state_handle) = env.init().await.unwrap();

        set_device_online(&state).await;

        state.event_hub.shutdown().await.unwrap();

        let err = state
            .shutdown()
            .await
            .expect_err("event hub error surfaces");
        assert!(matches!(err, ServerErr::EventsErr(_)));
        state_handle.await;

        env.assert_storage_shut_down().await;
    }

    #[tokio::test]
    async fn storage_shutdown_error_does_not_abort_teardown() {
        let env = TestEnv::valid().await;
        let (state, state_handle) = env.init().await.unwrap();

        state.storage.shutdown().await.unwrap();

        let err = state.shutdown().await.expect_err("storage error surfaces");
        assert!(matches!(err, ServerErr::DiskErr(_)));
        state_handle.await;
    }

    #[tokio::test]
    async fn token_mngr_shutdown_error_is_surfaced() {
        let env = TestEnv::valid().await;
        let (state, state_handle) = env.init().await.unwrap();

        set_device_online(&state).await;

        state.token_mngr.shutdown().await.unwrap();

        let err = state
            .shutdown()
            .await
            .expect_err("token manager error surfaces");
        assert!(matches!(err, ServerErr::AuthnErr(_)));
        state_handle.await;

        env.assert_storage_shut_down().await;
    }

    #[tokio::test]
    async fn success_with_scanner_enabled() {
        let env = TestEnv::valid().await;

        let (state, state_handle) = env.init().await.unwrap();

        state.shutdown().await.unwrap();
        tokio::time::timeout(HANG_GUARD, state_handle)
            .await
            .expect("every actor task, including the scanner's, should join after shutdown");
    }

    #[tokio::test]
    async fn returns_first_error_with_multiple_failures() {
        let env = TestEnv::valid().await;
        let (state, state_handle) = env.init().await.unwrap();

        state.syncer.shutdown().await.unwrap();
        state.token_mngr.shutdown().await.unwrap();

        let err = state.shutdown().await.unwrap_err();
        assert!(
            matches!(err, ServerErr::SyncErr(_)),
            "the syncer shuts down before the token manager, so its error should be returned"
        );

        tokio::time::timeout(HANG_GUARD, state_handle)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn continues_past_storage_substore_failure() {
        let env = TestEnv::valid().await;
        let (state, state_handle) = env.init().await.unwrap();

        state.storage.git_commits.shutdown().await.unwrap();

        let err = state.shutdown().await.unwrap_err();
        assert!(matches!(err, ServerErr::DiskErr(_)));

        tokio::time::timeout(HANG_GUARD, state_handle)
            .await
            .expect("the other stores and the token manager should still shut down");
    }
}
