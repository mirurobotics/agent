// internal crates
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::disk::{Capacities, DiskErr, Layout, SpawnedStorage, Storage};
use miru_daemon::filesys::{dirs, files, WriteOptions};
use miru_daemon::models::{self, device};

// external crates
use tokio::time::Duration;

// Outer wall-clock net around join handles in each test. Purely hang
// protection -- its value is NOT part of the verified behavior. It
// must absorb coverage-instrumented, loaded-machine runs, so keep it
// generous; on success it never elapses and costs nothing.
const HANG_GUARD: Duration = Duration::from_secs(60);

pub mod default_capacities {
    use super::*;

    #[test]
    fn default() {
        let actual = Capacities::default();
        let expected = Capacities {
            cfg_insts: 1000,
            cfg_inst_content: 1000,
            deployments: 100,
            releases: 1000,
            file_rules: 1000,
            git_commits: 100,
        };
        assert_eq!(actual, expected);
    }
}

pub mod init {
    use super::*;

    #[tokio::test]
    async fn init_and_shutdown() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let capacities = Capacities::default();
        let storage = Storage::init(&layout, capacities, "test_device".to_string())
            .await
            .unwrap()
            .storage;

        storage.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn shutdown_while_online() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let capacities = Capacities::default();
        let storage = Storage::init(&layout, capacities, "test_device".to_string())
            .await
            .unwrap()
            .storage;

        storage
            .device
            .patch(device::Updates {
                status: Some(models::DeviceStatus::Online),
                ..device::Updates::empty()
            })
            .await
            .unwrap();

        storage.shutdown().await.unwrap();

        let device = files::read_json::<models::Device>(&layout.device())
            .await
            .unwrap();
        assert_eq!(device.status, models::DeviceStatus::Offline);
    }

    #[tokio::test]
    async fn init_fails_when_device_path_is_a_directory() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());

        dirs::create(&layout.root().subdir("device.json"))
            .await
            .unwrap();

        let result = Storage::init(&layout, Capacities::default(), "test_device".to_string()).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn init_fails_when_cfg_inst_content_path_is_a_file() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());

        let contents_file = layout
            .resources()
            .subdir("config_instances")
            .file("contents");
        files::write_string(&contents_file, "not a directory", WriteOptions::default())
            .await
            .unwrap();

        let result = Storage::init(&layout, Capacities::default(), "test_device".to_string()).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn init_fails_when_deployments_path_is_a_directory() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());

        dirs::create(&layout.resources().subdir("deployments.json"))
            .await
            .unwrap();

        let result = Storage::init(&layout, Capacities::default(), "test_device".to_string()).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn shutdown_twice_returns_error() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let capacities = Capacities::default();
        let storage = Storage::init(&layout, capacities, "test_device".to_string())
            .await
            .unwrap()
            .storage;

        storage.shutdown().await.unwrap();

        storage.shutdown().await.unwrap_err();
    }

    #[tokio::test]
    async fn shutdown_with_pre_closed_substore() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let capacities = Capacities::default();
        let storage = Storage::init(&layout, capacities, "test_device".to_string())
            .await
            .unwrap()
            .storage;

        storage.cfg_insts.index.shutdown().await.unwrap();

        storage.shutdown().await.unwrap_err();
    }

    #[tokio::test]
    async fn shutdown_with_pre_closed_releases() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let capacities = Capacities::default();
        let storage = Storage::init(&layout, capacities, "test_device".to_string())
            .await
            .unwrap()
            .storage;

        storage.releases.shutdown().await.unwrap();

        storage.shutdown().await.unwrap_err();
    }

    #[tokio::test]
    async fn shutdown_with_pre_closed_file_rules() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let capacities = Capacities::default();
        let storage = Storage::init(&layout, capacities, "test_device".to_string())
            .await
            .unwrap()
            .storage;

        storage.file_rules.shutdown().await.unwrap();

        storage.shutdown().await.unwrap_err();
    }
}

pub mod shutdown {
    use super::*;

    #[tokio::test]
    async fn all_workers_exit_after_success() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let SpawnedStorage { storage, workers } =
            Storage::init(&layout, Capacities::default(), "test_device".to_string())
                .await
                .unwrap();

        storage.shutdown().await.unwrap();

        tokio::time::timeout(HANG_GUARD, workers).await.unwrap();
    }

    #[tokio::test]
    async fn attempts_all_stores_after_early_failure() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let SpawnedStorage { storage, workers } =
            Storage::init(&layout, Capacities::default(), "test_device".to_string())
                .await
                .unwrap();

        storage.cfg_insts.index.shutdown().await.unwrap();

        let err = storage.shutdown().await.unwrap_err();
        assert!(matches!(err, DiskErr::CacheErr(_)));

        tokio::time::timeout(HANG_GUARD, workers)
            .await
            .expect("the later stores should still shut down");
    }

    #[tokio::test]
    async fn returns_first_error_with_multiple_failures() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let SpawnedStorage { storage, workers } =
            Storage::init(&layout, Capacities::default(), "test_device".to_string())
                .await
                .unwrap();

        storage.device.shutdown().await.unwrap();
        storage.deployments.shutdown().await.unwrap();

        let err = storage.shutdown().await.unwrap_err();
        assert!(
            matches!(err, DiskErr::FileSysErr(_)),
            "the device store's error should win over the deployments store's: {err:?}"
        );

        tokio::time::timeout(HANG_GUARD, workers).await.unwrap();
    }
}
