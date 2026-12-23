// internal crates
use super::*;

#[tokio::test]
async fn non_actionable_deployments_skipped() {
    let fixture = Fixture::new().await;

    let dpl_1 = make_deployment("dpl-noop-1", DplTarget::Staged, DplActivity::Staged, vec![]);
    let dpl_2 = make_deployment("dpl-noop-2", DplTarget::Staged, DplActivity::Staged, vec![]);
    fixture.seed_deployment(&dpl_1).await;
    fixture.seed_deployment(&dpl_2).await;

    let outcomes = fixture.apply().await.unwrap();
    assert!(outcomes.is_empty());
}

#[tokio::test]
async fn steady_state_deployed_is_noop() {
    let fixture = Fixture::new().await;

    let cfg_inst = make_cfg_inst(fixture.fixture_path("already-deployed.json"));
    fixture.seed_cfg_inst(&cfg_inst, "content".into()).await;

    let dpl = make_deployment(
        "dpl-steady",
        DplTarget::Deployed,
        DplActivity::Deployed,
        vec![cfg_inst.id.clone()],
    );
    fixture.seed_deployment(&dpl).await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-steady".into(),
            activity: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            attempts: 0,
            has_error: false,
            has_wait: false,
            in_cooldown: false,
            transitioned: false,
        }
    );
}
