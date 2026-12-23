// internal crates
use super::*;

#[tokio::test]
async fn remove_one_file() {
    let fixture = Fixture::new().await;
    let cfg_inst = seed_and_deploy(&fixture, "config.json", r#"{"v": 1}"#).await;
    let dest = filesys::File::new(&cfg_inst.filepath);
    assert!(dest.path().exists(), "file should exist before removal");

    let dpl = fixture.new_removing(std::slice::from_ref(&cfg_inst));
    fixture.remove(&dpl, &[]).await.unwrap();
    assert!(
        !dest.path().exists(),
        "file should be deleted after removal"
    );
}

#[tokio::test]
async fn remove_multiple_files() {
    let fixture = Fixture::new().await;
    let a_cfg = seed_and_deploy(&fixture, "a.json", r#"{"a": 1}"#).await;
    let b_cfg = seed_and_deploy(&fixture, "nested/b.json", r#"{"b": 2}"#).await;
    let dest_a = filesys::File::new(&a_cfg.filepath);
    let dest_b = filesys::File::new(&b_cfg.filepath);

    let dpl = fixture.new_removing(&[a_cfg, b_cfg]);
    fixture.remove(&dpl, &[]).await.unwrap();
    assert!(!dest_a.path().exists(), "a.json should be deleted");
    assert!(!dest_b.path().exists(), "b.json should be deleted");
}

#[tokio::test]
async fn keeps_protected_files() {
    let fixture = Fixture::new().await;
    let keep_cfg = seed_and_deploy(&fixture, "keep.json", r#"{"keep": true}"#).await;
    let remove_cfg = seed_and_deploy(&fixture, "remove.json", r#"{"remove": true}"#).await;
    let keep_file = filesys::File::new(&keep_cfg.filepath);
    let remove_file = filesys::File::new(&remove_cfg.filepath);

    let dpl = fixture.new_removing(&[keep_cfg, remove_cfg]);
    fixture
        .remove(&dpl, std::slice::from_ref(&keep_file))
        .await
        .unwrap();

    assert!(keep_file.path().exists(), "protected file should survive");
    assert!(
        !remove_file.path().exists(),
        "unprotected file should be deleted"
    );
}

#[tokio::test]
async fn idempotent_when_file_missing() {
    let fixture = Fixture::new().await;
    let filepath = fixture.fixture_path("nonexistent.json").await;
    let cfg_inst = ConfigInstance {
        filepath,
        ..Default::default()
    };
    fixture.seed_cfg_inst(&cfg_inst, "{}".to_string()).await;

    let dpl = fixture.new_removing(std::slice::from_ref(&cfg_inst));
    fixture.remove(&dpl, &[]).await.unwrap();
}

#[tokio::test]
async fn empty_config_instance_ids_is_noop() {
    let fixture = Fixture::new().await;
    let dpl = Deployment {
        target_status: DplTarget::Archived,
        activity_status: DplActivity::Removing,
        config_instance_ids: vec![],
        ..Default::default()
    };
    fixture.remove(&dpl, &[]).await.unwrap();
}

#[tokio::test]
async fn delete_error_is_propagated() {
    let fixture = Fixture::new().await;

    let dest_dir = fixture.temp_dir.subdir("config.json");
    dirs::create(&dest_dir).await.unwrap();
    let dest = filesys::File::new(dest_dir.path().clone());
    let cfg_inst = ConfigInstance {
        filepath: dest.path().display().to_string(),
        ..Default::default()
    };
    fixture
        .seed_cfg_inst(&cfg_inst, r#"{"v": 1}"#.to_string())
        .await;

    let dpl = fixture.new_removing(std::slice::from_ref(&cfg_inst));
    let result = fixture.remove(&dpl, &[]).await;

    assert!(
        matches!(result, Err(DeployErr::FileSysErr(_))),
        "remove should return error when deletion fails, got {result:?}"
    );
    assert!(
        dest.path().is_dir(),
        "directory destination should still exist since delete was blocked"
    );
}

async fn seed_and_deploy(fixture: &Fixture, rel: &str, content: &str) -> ConfigInstance {
    let filepath = fixture.fixture_path(rel).await;
    let cfg_inst = ConfigInstance {
        filepath,
        ..Default::default()
    };
    fixture.seed_cfg_inst(&cfg_inst, content.to_string()).await;
    let deploy_dpl = fixture.new_queued(std::slice::from_ref(&cfg_inst));
    fixture.deploy(&deploy_dpl).await.unwrap();
    cfg_inst
}
