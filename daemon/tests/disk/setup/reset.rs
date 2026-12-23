// internal crates
use super::*;

const PRIVATE_KEY_CONTENTS: &str = "private-key-contents";
const PUBLIC_KEY_CONTENTS: &str = "public-key-contents";

#[tokio::test]
async fn preserves_keys_and_writes_marker() {
    let dir = test_dirs::temp("testing").unwrap();
    let layout = Layout::new(dir.to_dir());
    write_existing_keys(&layout).await;

    test_files::seed(&layout.device(), "{\"some\":\"stale\"}").await;

    let device = Device::default();
    let settings = Settings::default();
    disk::setup::reset(&layout, &device, &settings, "v9.9.9")
        .await
        .unwrap();

    assert_keys_preserved(&layout).await;

    let on_disk_device = files::read_json::<Device>(&layout.device()).await.unwrap();
    assert_eq!(on_disk_device, device);
    let on_disk_settings = files::read_json::<Settings>(&layout.settings())
        .await
        .unwrap();
    assert_eq!(on_disk_settings, settings);

    assert_default_token(&layout).await;
    assert_marker(&layout, "v9.9.9").await;

    assert!(!layout.resources().exists());
    assert!(layout.events_dir().exists());
}

#[tokio::test]
async fn wipes_resources_subtree() {
    let dir = test_dirs::temp("testing").unwrap();
    let layout = Layout::new(dir.to_dir());
    write_existing_keys(&layout).await;

    let stale = layout.config_instance_content().file("stale.json");
    test_files::seed(&stale, "{}").await;
    assert!(stale.exists());

    disk::setup::reset(&layout, &Device::default(), &Settings::default(), "v1.0.0")
        .await
        .unwrap();

    assert!(!stale.exists());
    assert!(!layout.resources().exists());
}

#[tokio::test]
async fn keeps_latest_calibrations() {
    let dir = test_dirs::temp("testing").unwrap();
    let layout = Layout::new(dir.to_dir());
    write_existing_keys(&layout).await;

    let index = layout.calibrations().latest().index();
    test_files::seed(&index, r#"{"entries":[]}"#).await;

    disk::setup::reset(&layout, &Device::default(), &Settings::default(), "v1.0.0")
        .await
        .unwrap();

    assert_eq!(
        files::read_string(&index).await.unwrap(),
        r#"{"entries":[]}"#
    );
}

#[tokio::test]
async fn wipes_events_subtree() {
    let dir = test_dirs::temp("testing").unwrap();
    let layout = Layout::new(dir.to_dir());
    write_existing_keys(&layout).await;

    let stale = layout.events_dir().file("events.jsonl");
    test_files::seed(&stale, "{}").await;
    assert!(stale.exists());

    disk::setup::reset(&layout, &Device::default(), &Settings::default(), "v1.0.0")
        .await
        .unwrap();

    assert!(!stale.exists());
    assert!(layout.events_dir().exists());
    assert!(!layout.events_dir().file("events.jsonl").exists());
}

#[tokio::test]
async fn no_prior_state() {
    let dir = test_dirs::temp("testing").unwrap();
    let layout = Layout::new(dir.to_dir());

    disk::setup::reset(&layout, &Device::default(), &Settings::default(), "v0.1.0")
        .await
        .unwrap();

    assert!(layout.device().exists());
    assert!(layout.settings().exists());
    assert!(layout.auth().token().exists());
    assert_marker(&layout, "v0.1.0").await;
    assert!(layout.events_dir().exists());
}

#[tokio::test]
async fn overwrites_existing_marker() {
    let dir = test_dirs::temp("testing").unwrap();
    let layout = Layout::new(dir.to_dir());
    write_existing_keys(&layout).await;

    let layout_root = layout.root();
    dirs::create_if_absent(&layout_root).await.unwrap();
    disk::agent_version::write(&layout.agent_version(), "v0.0.1")
        .await
        .unwrap();

    disk::setup::reset(&layout, &Device::default(), &Settings::default(), "v0.0.2")
        .await
        .unwrap();

    assert_marker(&layout, "v0.0.2").await;
}

async fn write_existing_keys(layout: &Layout) {
    let auth_dir = layout.auth();
    dirs::create_if_absent(&auth_dir.root).await.unwrap();
    test_files::seed(&auth_dir.private_key(), PRIVATE_KEY_CONTENTS).await;
    test_files::seed(&auth_dir.public_key(), PUBLIC_KEY_CONTENTS).await;
}

async fn assert_keys_preserved(layout: &Layout) {
    let auth_dir = layout.auth();
    let private_key = files::read_string(&auth_dir.private_key())
        .await
        .expect("private key should still exist after reset");
    let public_key = files::read_string(&auth_dir.public_key())
        .await
        .expect("public key should still exist after reset");
    assert_eq!(private_key, PRIVATE_KEY_CONTENTS);
    assert_eq!(public_key, PUBLIC_KEY_CONTENTS);
}

async fn assert_default_token(layout: &Layout) {
    let token = files::read_json::<authn::Token>(&layout.auth().token())
        .await
        .unwrap();
    assert_eq!(token, authn::Token::default());
}

async fn assert_marker(layout: &Layout, expected_version: &str) {
    let marker = disk::agent_version::read(&layout.agent_version())
        .await
        .expect("marker read should succeed")
        .expect("marker should exist after reset");
    assert_eq!(marker, expected_version);
}
