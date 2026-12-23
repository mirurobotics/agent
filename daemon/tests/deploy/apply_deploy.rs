// internal crates
use super::*;

#[tokio::test]
async fn empty_store() {
    let fixture = Fixture::new().await;
    let outcomes = fixture.apply().await.unwrap();
    assert!(outcomes.is_empty());
}

#[tokio::test]
async fn conflicting_deployments() {
    let fixture = Fixture::new().await;

    let ci1 = make_cfg_inst(fixture.fixture_path("a.json"));
    let ci2 = make_cfg_inst(fixture.fixture_path("b.json"));
    fixture.seed_cfg_inst(&ci1, "{}".into()).await;
    fixture.seed_cfg_inst(&ci2, "{}".into()).await;

    fixture.seed_for_deploy("dpl-1", &[&ci1]).await;
    fixture.seed_for_deploy("dpl-2", &[&ci2]).await;

    match fixture.apply().await {
        Ok(_) => panic!("expected ConflictingDeployments error, got Ok"),
        Err(DeployErr::ConflictingDeployments(err)) => {
            assert_eq!(err.ids.len(), 2);
            assert!(err.ids.contains(&"dpl-1".to_string()));
            assert!(err.ids.contains(&"dpl-2".to_string()));
        }
        Err(other) => panic!("expected ConflictingDeployments, got: {other:?}"),
    }
}

#[tokio::test]
async fn failed_deployment_excluded() {
    let fixture = Fixture::new().await;

    let mut dpl = make_deployment(
        "dpl-failed",
        DplTarget::Deployed,
        DplActivity::Queued,
        vec![],
    );
    dpl.error_status = DplErrStatus::Failed;
    fixture.seed_deployment(&dpl).await;

    let outcomes = fixture.apply().await.unwrap();
    assert!(
        outcomes.is_empty(),
        "find_target_deployed should exclude a failed deployment"
    );
}

#[tokio::test]
async fn failed_deployment_does_not_conflict_with_healthy() {
    let fixture = Fixture::new().await;

    let cfg_inst = make_cfg_inst(fixture.fixture_path("healthy.json"));
    fixture
        .seed_cfg_inst(&cfg_inst, "healthy-content".into())
        .await;

    let mut failed = make_deployment(
        "dpl-failed",
        DplTarget::Deployed,
        DplActivity::Queued,
        vec![],
    );
    failed.error_status = DplErrStatus::Failed;

    fixture.seed_for_deploy("dpl-healthy", &[&cfg_inst]).await;
    fixture.seed_deployment(&failed).await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-healthy".into(),
            activity: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            attempts: 0,
            has_error: false,
            has_wait: false,
            in_cooldown: false,
            transitioned: true,
        }
    );

    let file = File::new(&cfg_inst.filepath);
    assert!(
        file.exists(),
        "healthy deployment file should exist on disk"
    );
    assert_eq!(files::read_string(&file).await.unwrap(), "healthy-content");
}

#[tokio::test]
async fn single_queued_to_deployed() {
    let fixture = Fixture::new().await;

    let cfg_inst = make_cfg_inst(fixture.fixture_path("test/filepath.json"));
    fixture
        .seed_cfg_inst(&cfg_inst, r#"{"speed": 4}"#.into())
        .await;

    fixture.seed_for_deploy("dpl-1", &[&cfg_inst]).await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-1".into(),
            activity: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            attempts: 0,
            has_error: false,
            has_wait: false,
            in_cooldown: false,
            transitioned: true,
        }
    );

    let file = File::new(&cfg_inst.filepath);
    assert!(file.exists(), "deployed file should exist on disk");
    let content = files::read_string(&file).await.unwrap();
    assert_eq!(content, r#"{"speed": 4}"#);
}

#[tokio::test]
async fn multiple_config_instances() {
    let fixture = Fixture::new().await;

    let ci1 = make_cfg_inst(fixture.fixture_path("a.json"));
    let ci2 = make_cfg_inst(fixture.fixture_path("b.yaml"));
    let ci3 = make_cfg_inst(fixture.fixture_path("nested/c.toml"));
    let ci4 = make_cfg_inst(fixture.fixture_path("a/super/nested/file.txt"));
    fixture.seed_cfg_inst(&ci1, "content-a".into()).await;
    fixture.seed_cfg_inst(&ci2, "content-b".into()).await;
    fixture.seed_cfg_inst(&ci3, "content-c".into()).await;
    fixture.seed_cfg_inst(&ci4, "content-d".into()).await;

    fixture
        .seed_for_deploy("dpl-multi", &[&ci1, &ci2, &ci3, &ci4])
        .await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-multi".into(),
            activity: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            attempts: 0,
            has_error: false,
            has_wait: false,
            in_cooldown: false,
            transitioned: true,
        }
    );

    assert_file_content(&ci1.filepath, "content-a").await;
    assert_file_content(&ci2.filepath, "content-b").await;
    assert_file_content(&ci3.filepath, "content-c").await;
    assert_file_content(&ci4.filepath, "content-d").await;
}

#[tokio::test]
async fn from_archived_activity() {
    let fixture = Fixture::new().await;

    let cfg_inst = make_cfg_inst(fixture.fixture_path("re-deploy.json"));
    fixture.seed_cfg_inst(&cfg_inst, "re-deployed".into()).await;

    let dpl = make_deployment(
        "dpl-redeploy",
        DplTarget::Deployed,
        DplActivity::Archived,
        vec![cfg_inst.id.clone()],
    );
    fixture.seed_deployment(&dpl).await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-redeploy".into(),
            activity: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            attempts: 0,
            has_error: false,
            has_wait: false,
            in_cooldown: false,
            transitioned: true,
        }
    );
}

#[tokio::test]
async fn replacement_removes_old_keeps_shared_creates_new() {
    let fixture = Fixture::new().await;

    let ci_old_only = make_cfg_inst(fixture.fixture_path("old-only.json"));
    let ci_shared = make_cfg_inst(fixture.fixture_path("shared.json"));
    let ci_new_only = make_cfg_inst(fixture.fixture_path("new-only.json"));
    fixture.seed_cfg_inst(&ci_old_only, "x".into()).await;
    fixture.seed_cfg_inst(&ci_shared, "y-old".into()).await;
    fixture.seed_cfg_inst(&ci_new_only, "z".into()).await;

    fixture.deploy("dpl-a", &[&ci_old_only, &ci_shared]).await;

    fixture
        .seed_cfg_inst_content(&ci_shared, "y-new".into())
        .await;

    fixture
        .seed_for_deploy("dpl-b", &[&ci_shared, &ci_new_only])
        .await;
    fixture
        .seed_for_removal("dpl-a", &[&ci_old_only, &ci_shared])
        .await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 2);

    let old_only = File::new(&ci_old_only.filepath);
    let shared = File::new(&ci_shared.filepath);
    let new_only = File::new(&ci_new_only.filepath);

    assert!(
        !old_only.path().exists(),
        "old-only file should be deleted after replacement"
    );

    assert!(shared.path().exists(), "shared file should survive");
    assert_file_content(&ci_shared.filepath, "y-new").await;

    assert!(new_only.path().exists(), "new-only file should be created");
    assert_file_content(&ci_new_only.filepath, "z").await;
}

async fn assert_file_content(filepath: &str, expected: &str) {
    let content = files::read_string(&File::new(filepath)).await.unwrap();
    assert_eq!(content, expected);
}
