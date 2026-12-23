// internal crates
use crate::test_utils::filesys::{dirs as test_dirs, files as test_files};
use miru_daemon::authn;
use miru_daemon::disk::{self, Layout, Settings};
use miru_daemon::filesys::{self, dirs, files, PathExt, WriteOptions};
use miru_daemon::models::Device;

pub mod bootstrap {
    use super::*;

    const AGENT_VERSION: &str = "v0.0.0";

    #[tokio::test]
    async fn src_public_key_file_doesnt_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let settings = Settings::default();

        let (private_key_file, public_key_file) = create_temp_key_files(&layout).await;
        files::delete(&public_key_file).await.unwrap();

        let device = Device::default();
        disk::setup::bootstrap(
            &layout,
            &device,
            &settings,
            &private_key_file,
            &public_key_file,
            AGENT_VERSION,
        )
        .await
        .unwrap_err();
    }

    #[tokio::test]
    async fn src_private_key_file_doesnt_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let settings = Settings::default();

        let (private_key_file, public_key_file) = create_temp_key_files(&layout).await;
        files::delete(&private_key_file).await.unwrap();

        let device = Device::default();
        disk::setup::bootstrap(
            &layout,
            &device,
            &settings,
            &private_key_file,
            &public_key_file,
            AGENT_VERSION,
        )
        .await
        .unwrap_err();
    }

    #[tokio::test]
    async fn clean_install() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let settings = Settings::default();

        let (private_key_file, public_key_file) = create_temp_key_files(&layout).await;

        let device = Device::default();
        disk::setup::bootstrap(
            &layout,
            &device,
            &settings,
            &private_key_file,
            &public_key_file,
            AGENT_VERSION,
        )
        .await
        .unwrap();

        validate_storage(&layout).await;
    }

    #[tokio::test]
    async fn device_file_already_exists() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let settings = Settings::default();

        let (private_key_file, public_key_file) = create_temp_key_files(&layout).await;

        let device_file = layout.device();
        files::write_json(
            &device_file,
            &Device::default(),
            WriteOptions::OVERWRITE_ATOMIC,
        )
        .await
        .unwrap();

        let device = Device::default();
        disk::setup::bootstrap(
            &layout,
            &device,
            &settings,
            &private_key_file,
            &public_key_file,
            AGENT_VERSION,
        )
        .await
        .unwrap();

        validate_storage(&layout).await;
    }

    #[tokio::test]
    async fn auth_directory_already_exists() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());

        let (private_key_file, public_key_file) = create_temp_key_files(&layout).await;

        let auth_dir = layout.auth();
        dirs::create(&auth_dir.root).await.unwrap();

        let device = Device::default();
        let settings = Settings::default();
        disk::setup::bootstrap(
            &layout,
            &device,
            &settings,
            &private_key_file,
            &public_key_file,
            AGENT_VERSION,
        )
        .await
        .unwrap();

        validate_storage(&layout).await;
    }

    #[tokio::test]
    async fn private_key_file_already_exists() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());

        let (private_key_file, public_key_file) = create_temp_key_files(&layout).await;

        let device = Device::default();
        let settings = Settings::default();
        disk::setup::bootstrap(
            &layout,
            &device,
            &settings,
            &private_key_file,
            &public_key_file,
            AGENT_VERSION,
        )
        .await
        .unwrap();

        validate_storage(&layout).await;
    }

    #[tokio::test]
    async fn public_key_file_already_exists() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());

        let (private_key_file, public_key_file) = create_temp_key_files(&layout).await;

        let device = Device::default();
        let settings = Settings::default();
        disk::setup::bootstrap(
            &layout,
            &device,
            &settings,
            &private_key_file,
            &public_key_file,
            AGENT_VERSION,
        )
        .await
        .unwrap();

        validate_storage(&layout).await;
    }

    #[tokio::test]
    async fn storage_directory_already_exists() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let settings = Settings::default();

        let (private_key_file, public_key_file) = create_temp_key_files(&layout).await;

        let resources_dir = layout.resources();
        let subfile = resources_dir.file("test");
        test_files::seed(&subfile, "test").await;
        assert!(subfile.exists());

        let device = Device::default();
        disk::setup::bootstrap(
            &layout,
            &device,
            &settings,
            &private_key_file,
            &public_key_file,
            "v0.0.0",
        )
        .await
        .unwrap();

        validate_storage(&layout).await;

        assert!(!subfile.exists(), "stale resources should be deleted");
    }

    #[tokio::test]
    async fn events_directory_already_exists() {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let settings = Settings::default();

        let (private_key_file, public_key_file) = create_temp_key_files(&layout).await;

        let events_dir = layout.events_dir();
        let subfile = events_dir.file("events.jsonl");
        test_files::seed(&subfile, "{\"id\":1}\n").await;
        assert!(subfile.exists());

        let device = Device::default();
        disk::setup::bootstrap(
            &layout,
            &device,
            &settings,
            &private_key_file,
            &public_key_file,
            AGENT_VERSION,
        )
        .await
        .unwrap();

        validate_storage(&layout).await;

        assert!(!subfile.exists(), "stale events should be deleted");
    }

    async fn create_temp_key_files(layout: &Layout) -> (filesys::File, filesys::File) {
        let temp_dir = layout.temp_dir();
        let private_key_file = temp_dir.file("private_key.pem");
        test_files::seed(&private_key_file, "test").await;
        let public_key_file = temp_dir.file("public_key.pem");
        test_files::seed(&public_key_file, "test").await;

        (private_key_file, public_key_file)
    }

    async fn validate_storage(layout: &Layout) {
        let device_file = layout.device();
        let device_file_content = files::read_json::<Device>(&device_file).await.unwrap();
        assert_eq!(device_file_content, Device::default());

        let settings_file = layout.settings();
        let settings_content = files::read_json::<Settings>(&settings_file).await.unwrap();
        assert_eq!(settings_content, Settings::default());

        let auth_layout = layout.auth();
        let token_file = auth_layout.token();
        assert!(token_file.exists());

        let private_key_file = auth_layout.private_key();
        assert!(private_key_file.exists());
        let private_key_contents = files::read_string(&private_key_file).await.unwrap();
        assert!(!private_key_contents.is_empty());

        let public_key_file = auth_layout.public_key();
        assert!(public_key_file.exists());
        let public_key_contents = files::read_string(&public_key_file).await.unwrap();
        assert!(!public_key_contents.is_empty());

        let events_dir = layout.events_dir();
        assert!(events_dir.exists());

        let marker = disk::agent_version::read(&layout.agent_version())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(marker, AGENT_VERSION);
    }
}

#[path = "setup_reset.rs"]
pub mod reset;
