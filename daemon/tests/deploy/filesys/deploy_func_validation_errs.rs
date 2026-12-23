// internal crates
use super::*;
use miru_daemon::filesys::PathExt;

#[tokio::test]
async fn wrong_target_status_returns_error() {
    let fixture = Fixture::new().await;
    let cfg_inst = ConfigInstance {
        filepath: fixture.fixture_path("test/filepath").await,
        ..Default::default()
    };
    fixture
        .seed_cfg_inst(&cfg_inst, "{\"ok\": true}".to_string())
        .await;

    let deployment = fixture.new_staged(std::slice::from_ref(&cfg_inst));

    let result = fixture.deploy(&deployment).await;
    match result {
        Err(DeployErr::InvalidDeploymentTarget(err)) => {
            assert_eq!(err.deployment_id, deployment.id);
            assert_eq!(err.target_status, DplTarget::Staged);
        }
        _ => panic!("expected InvalidDeploymentTarget error"),
    }
}

#[tokio::test]
async fn empty_config_instance_ids_returns_error() {
    let fixture = Fixture::new().await;
    let deployment = fixture.new_queued(&[]);

    let result = fixture.deploy(&deployment).await;
    assert!(matches!(result, Err(DeployErr::EmptyConfigInstances(_))));
}

#[tokio::test]
async fn missing_config_instance_returns_error() {
    let fixture = Fixture::new().await;
    let deployment = Deployment {
        target_status: DplTarget::Deployed,
        config_instance_ids: vec!["nonexistent-id".to_string()],
        ..Default::default()
    };
    let result = fixture.deploy(&deployment).await;
    assert!(
        matches!(result, Err(DeployErr::CacheErr(_))),
        "expected CacheErr for missing config instance, got {result:?}"
    );
}

#[tokio::test]
async fn missing_content_returns_error() {
    let fixture = Fixture::new().await;
    let cfg_inst = ConfigInstance {
        filepath: fixture.fixture_path("test/filepath").await,
        ..Default::default()
    };
    fixture
        .cfg_inst_index
        .write(
            cfg_inst.id.clone(),
            cfg_inst.clone(),
            |_, _| false,
            Overwrite::Allow,
        )
        .await
        .unwrap();

    let deployment = fixture.new_queued(&[cfg_inst]);
    let result = fixture.deploy(&deployment).await;
    assert!(
        matches!(result, Err(DeployErr::CacheErr(_))),
        "expected CacheErr for missing config content, got {result:?}"
    );
}

#[tokio::test]
async fn duplicate_cfg_inst_filepaths() {
    let fixture = Fixture::new().await;

    let filepath = fixture
        .temp_dir
        .path()
        .join("config.json")
        .display()
        .to_string();

    let cfg_inst_1 = ConfigInstance {
        filepath: filepath.clone(),
        ..Default::default()
    };
    let cfg_inst_2 = ConfigInstance {
        filepath: filepath.clone(),
        ..Default::default()
    };
    fixture
        .seed_cfg_inst(&cfg_inst_1, "content_1".to_string())
        .await;
    fixture
        .seed_cfg_inst(&cfg_inst_2, "content_2".to_string())
        .await;

    let deployment = fixture.new_queued(&[cfg_inst_1, cfg_inst_2]);
    let result = fixture.deploy(&deployment).await;

    assert!(
        matches!(result, Err(DeployErr::DuplicateFilepath(_))),
        "expected DuplicateFilepath error, got {result:?}"
    );
}

#[tokio::test]
async fn duplicate_cfg_inst_filepaths_after_normalization() {
    let fixture = Fixture::new().await;

    let base = fixture.temp_dir.path().display().to_string();
    let raw_a = format!("{base}/./config.json");
    let raw_b = format!("{base}/config.json");
    assert_ne!(raw_a, raw_b, "raw strings must differ for this test");

    let cfg_inst_1 = ConfigInstance {
        filepath: raw_a,
        ..Default::default()
    };
    let cfg_inst_2 = ConfigInstance {
        filepath: raw_b,
        ..Default::default()
    };
    fixture
        .seed_cfg_inst(&cfg_inst_1, "content_1".to_string())
        .await;
    fixture
        .seed_cfg_inst(&cfg_inst_2, "content_2".to_string())
        .await;

    let deployment = fixture.new_queued(&[cfg_inst_1, cfg_inst_2]);
    let result = fixture.deploy(&deployment).await;

    assert!(
        matches!(result, Err(DeployErr::DuplicateFilepath(_))),
        "expected DuplicateFilepath error for normalized-duplicate paths, got {result:?}"
    );
}

#[tokio::test]
async fn relative_filepath_rejected() {
    let fixture = Fixture::new().await;
    let cfg_inst = ConfigInstance {
        filepath: "relative/config.json".to_string(),
        ..Default::default()
    };
    let content = "{\"relative\": true}".to_string();
    fixture.seed_cfg_inst(&cfg_inst, content).await;

    let deployment = fixture.new_queued(std::slice::from_ref(&cfg_inst));
    let result = fixture.deploy(&deployment).await;

    assert!(
        matches!(result, Err(DeployErr::PathNotAllowed(_))),
        "expected PathNotAllowed, got {result:?}"
    );

    assert!(
        !filesys::File::new(Path::new("relative").join("config.json")).exists(),
        "relative path file should not exist",
    );
}

#[tokio::test]
async fn rejects_parent_traversal_filepath() {
    let fixture = Fixture::new().await;
    let base = fixture.temp_dir.path().display().to_string();
    let traversal_path = format!("{base}/myapp/../passwd");
    let cfg_inst = ConfigInstance {
        filepath: traversal_path.clone(),
        ..Default::default()
    };
    fixture
        .seed_cfg_inst(&cfg_inst, "{\"traversal\": true}".to_string())
        .await;

    let deployment = fixture.new_queued(std::slice::from_ref(&cfg_inst));
    let result = fixture.deploy(&deployment).await;

    assert!(
        matches!(result, Err(DeployErr::PathNotAllowed(_))),
        "expected PathNotAllowed, got {result:?}"
    );

    assert!(
        !filesys::File::new(Path::new(&traversal_path)).exists(),
        "parent traversal path file should not exist",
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

    let deployment = fixture.new_queued(&[good_cfg, bad_cfg]);
    let result = fixture.deploy(&deployment).await;
    assert!(
        matches!(result, Err(DeployErr::PathNotAllowed(_))),
        "expected PathNotAllowed, got {result:?}"
    );

    assert!(
        !filesys::File::new(&good_path).exists(),
        "good.json should not exist — validate_cfg_insts must reject the deployment before any writes"
    );
    assert!(
        !filesys::File::new(PathBuf::from("relative").join("config.json")).exists(),
        "relative path must not be created"
    );
}
