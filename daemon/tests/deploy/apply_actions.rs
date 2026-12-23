// internal crates
use super::*;

#[tokio::test]
async fn staged_target_queued_activity_is_archived() {
    let fixture = Fixture::new().await;

    let dpl = make_deployment(
        "dpl-archive-1",
        DplTarget::Staged,
        DplActivity::Queued,
        vec![],
    );
    fixture.seed_deployment(&dpl).await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-archive-1".into(),
            activity: DplActivity::Archived,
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
async fn archived_target_queued_activity_is_archived() {
    let fixture = Fixture::new().await;

    let dpl = make_deployment(
        "dpl-archive-2",
        DplTarget::Archived,
        DplActivity::Queued,
        vec![],
    );
    fixture.seed_deployment(&dpl).await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-archive-2".into(),
            activity: DplActivity::Archived,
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
async fn archived_target_drifted_activity_is_archived() {
    let fixture = Fixture::new().await;

    let dpl = make_deployment(
        "dpl-archive-3",
        DplTarget::Archived,
        DplActivity::Drifted,
        vec![],
    );
    fixture.seed_deployment(&dpl).await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-archive-3".into(),
            activity: DplActivity::Archived,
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
async fn archived_target_staged_activity_is_archived() {
    let fixture = Fixture::new().await;

    let dpl = make_deployment(
        "dpl-archive-4",
        DplTarget::Archived,
        DplActivity::Staged,
        vec![],
    );
    fixture.seed_deployment(&dpl).await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-archive-4".into(),
            activity: DplActivity::Archived,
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

#[tokio::test]
async fn target_deployed_in_cooldown_waits() {
    let fixture = Fixture::new().await;

    let mut dpl = make_deployment("dpl-wait", DplTarget::Deployed, DplActivity::Queued, vec![]);
    dpl.set_cooldown(TimeDelta::minutes(60));
    fixture.seed_deployment(&dpl).await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-wait".into(),
            activity: DplActivity::Queued,
            error_status: DplErrStatus::None,
            attempts: 0,
            has_error: false,
            has_wait: true,
            in_cooldown: true,
            transitioned: false,
        }
    );
    let wait = outcomes[0].wait.unwrap();
    assert!(
        wait.num_seconds() > 3500,
        "wait should be ~60 min, got {}s",
        wait.num_seconds()
    );
}

#[tokio::test]
async fn actionable_in_cooldown_waits() {
    let fixture = Fixture::new().await;

    let mut dpl = make_deployment(
        "dpl-wait-act",
        DplTarget::Archived,
        DplActivity::Deployed,
        vec![],
    );
    dpl.set_cooldown(TimeDelta::minutes(60));
    fixture.seed_deployment(&dpl).await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-wait-act".into(),
            activity: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            attempts: 0,
            has_error: false,
            has_wait: true,
            in_cooldown: true,
            transitioned: false,
        }
    );
    let wait = outcomes[0].wait.unwrap();
    assert!(wait.num_seconds() > 3500);
}
