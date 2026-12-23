// internal crates
use super::*;

#[tokio::test]
async fn target_deployed_in_cooldown() {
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
async fn actionable_in_cooldown() {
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
