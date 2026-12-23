// internal crates
use super::*;

#[tokio::test]
async fn missing_cfg_inst_returns_error() {
    let fixture = Fixture::new().await;
    let cfg_inst = ConfigInstance {
        id: "nonexistent-ci".to_string(),
        filepath: fixture
            .temp_dir
            .path()
            .join("missing.json")
            .display()
            .to_string(),
        ..Default::default()
    };
    let dpl = fixture.new_removing(std::slice::from_ref(&cfg_inst));
    let result = fixture.remove(&dpl, &[]).await;
    assert!(
        matches!(result, Err(DeployErr::CacheErr(_))),
        "expected CacheErr for a missing index entry, got {result:?}"
    );
}

#[tokio::test]
async fn relative_filepath_rejected() {
    let fixture = Fixture::new().await;
    let cfg_inst = ConfigInstance {
        filepath: "relative/path.json".to_string(),
        ..Default::default()
    };
    fixture.seed_cfg_inst(&cfg_inst, "{}".to_string()).await;

    let dpl = fixture.new_removing(std::slice::from_ref(&cfg_inst));
    let result = fixture.remove(&dpl, &[]).await;
    assert!(
        matches!(result, Err(DeployErr::PathNotAllowed(_))),
        "should reject relative filepath with PathNotAllowed, got {result:?}"
    );
}

#[tokio::test]
async fn rejects_parent_traversal_filepath() {
    let fixture = Fixture::new().await;
    let tmp = test_dirs::temp("deploy-traversal").unwrap();
    let cfg_inst = ConfigInstance {
        filepath: tmp
            .path()
            .join("myapp")
            .join("..")
            .join("passwd")
            .display()
            .to_string(),
        ..Default::default()
    };
    fixture.seed_cfg_inst(&cfg_inst, "{}".to_string()).await;

    let dpl = fixture.new_removing(std::slice::from_ref(&cfg_inst));
    let result = fixture.remove(&dpl, &[]).await;
    assert!(
        matches!(result, Err(DeployErr::PathNotAllowed(_))),
        "expected PathNotAllowed, got {result:?}"
    );
}

#[tokio::test]
async fn rejects_invalid_filepath_after_valid_one() {
    let fixture = Fixture::new().await;

    let good_path = fixture.fixture_path("good.json").await;
    let good_cfg = fixture.seed_new_cfg_inst(&good_path, "good content").await;
    let bad_cfg = fixture
        .seed_new_cfg_inst("relative/config.json", "bad content")
        .await;

    test_files::seed(&filesys::File::new(&good_path), "on_disk_before_remove").await;

    let deployment = fixture.new_removing(&[good_cfg, bad_cfg]);
    let result = fixture.remove(&deployment, &[]).await;
    assert!(
        matches!(result, Err(DeployErr::PathNotAllowed(_))),
        "expected PathNotAllowed, got {result:?}"
    );

    assert!(
        filesys::File::new(&good_path).exists(),
        "good.json should still exist — validate_cfg_insts must reject before any deletes"
    );
    assert!(
        !filesys::File::new(PathBuf::from("relative").join("config.json")).exists(),
        "relative path must not be created"
    );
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
