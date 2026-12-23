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
