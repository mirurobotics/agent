// internal crates
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::disk::{self, Layout};
use miru_daemon::filesys::files;
use miru_daemon::models::{Device, DeviceStatus};
use miru_daemon::services::device as dvc_svc;
use miru_daemon::services::ServiceErr;

// external crates
use chrono::{DateTime, Utc};

pub mod errors {
    use super::*;

    #[tokio::test]
    async fn device_file_shutdown() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());

        let device_file = disk::Device::spawn_with_default(64, layout.device(), Device::default())
            .await
            .unwrap()
            .handle;
        device_file.shutdown().await.unwrap();

        let result = dvc_svc::get(&device_file).await;
        assert!(matches!(result, Err(ServiceErr::FileSysErr(_))));
    }
}

pub mod success {
    use super::*;

    #[tokio::test]
    async fn device_file_does_not_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());

        let device_file = disk::Device::spawn_with_default(64, layout.device(), Device::default())
            .await
            .unwrap()
            .handle;

        files::delete(&layout.device()).await.unwrap();

        let device = dvc_svc::get(&device_file).await.unwrap();
        assert_eq!(device, Device::default());
    }

    #[tokio::test]
    async fn device_file_exists() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());

        let device_file = disk::Device::spawn_with_default(64, layout.device(), Device::default())
            .await
            .unwrap()
            .handle;

        let result = dvc_svc::get(&device_file).await.unwrap();
        assert_eq!(result, Device::default());
    }

    #[tokio::test]
    async fn returns_custom_device_data() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());

        let custom_device = Device {
            id: "dev-42".to_string(),
            session_id: "sess-99".to_string(),
            name: "test-robot".to_string(),
            activated: true,
            status: DeviceStatus::Online,
            last_synced_at: DateTime::<Utc>::UNIX_EPOCH,
            last_connected_at: DateTime::<Utc>::UNIX_EPOCH,
            last_disconnected_at: DateTime::<Utc>::UNIX_EPOCH,
        };

        let device_file =
            disk::Device::spawn_with_default(64, layout.device(), custom_device.clone())
                .await
                .unwrap()
                .handle;

        let result = dvc_svc::get(&device_file).await.unwrap();
        assert_eq!(result, custom_device);
    }
}
