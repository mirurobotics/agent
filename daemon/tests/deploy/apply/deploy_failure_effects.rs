// internal crates
use super::*;

#[tokio::test]
async fn error_bumps_attempts_and_sets_cooldown() {
    let fixture = Fixture::new().await;

    let mut dpl = make_deployment(
        "dpl-attempts",
        DplTarget::Deployed,
        DplActivity::Queued,
        vec![],
    );
    dpl.attempts = 3;
    fixture.seed_deployment(&dpl).await;

    fixture.seed_for_removal("dpl-to-remove", &[]).await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-attempts".into(),
            activity: DplActivity::Queued,
            error_status: DplErrStatus::Retrying,
            attempts: 4,
            has_error: true,
            has_wait: true,
            in_cooldown: true,
            transitioned: true,
        }
    );
    assert!(matches!(
        outcomes[0].error,
        Some(DeployErr::EmptyConfigInstances(_))
    ));
}

#[tokio::test]
async fn max_retries_exceeded_enters_failed() {
    let fixture = Fixture::new().await;

    fixture.seed_for_deploy("dpl-maxed", &[]).await;

    fixture.seed_for_removal("dpl-to-remove", &[]).await;

    let policy = RetryPolicy {
        max_attempts: 1,
        ..RetryPolicy::default()
    };

    let outcomes = fixture.apply_with_retry_policy(policy).await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-maxed".into(),
            activity: DplActivity::Queued,
            error_status: DplErrStatus::Failed,
            attempts: 1,
            has_error: true,
            has_wait: true,
            in_cooldown: true,
            transitioned: true,
        }
    );
    assert!(matches!(
        outcomes[0].error,
        Some(DeployErr::EmptyConfigInstances(_))
    ));
}

#[tokio::test]
async fn archives_processed_on_deploy_failure() {
    let fixture = Fixture::new().await;

    fixture.seed_for_deploy("dpl-target", &[]).await;

    fixture
        .seed_deployment(&make_deployment(
            "dpl-to-archive",
            DplTarget::Archived,
            DplActivity::Queued,
            vec![],
        ))
        .await;

    let outcomes = fixture.apply().await.unwrap();

    assert_eq!(outcomes.len(), 2);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-target".into(),
            activity: DplActivity::Queued,
            error_status: DplErrStatus::Retrying,
            attempts: 1,
            has_error: true,
            has_wait: true,
            in_cooldown: true,
            transitioned: true,
        }
    );
    assert_eq!(
        ComparableOutcome::from(&outcomes[1]),
        ComparableOutcome {
            id: "dpl-to-archive".into(),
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
async fn deploy_failure_blocks_removals_but_not_archives() {
    let fixture = Fixture::new().await;

    fixture.seed_for_deploy("dpl-target", &[]).await;

    fixture
        .seed_deployment(&make_deployment(
            "dpl-to-archive",
            DplTarget::Archived,
            DplActivity::Queued,
            vec![],
        ))
        .await;

    fixture.seed_for_removal("dpl-to-remove", &[]).await;

    let outcomes = fixture.apply().await.unwrap();

    assert_eq!(
        outcomes.len(),
        2,
        "a removal is unsafe while the target has failed, so it should be skipped"
    );
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-target".into(),
            activity: DplActivity::Queued,
            error_status: DplErrStatus::Retrying,
            attempts: 1,
            has_error: true,
            has_wait: true,
            in_cooldown: true,
            transitioned: true,
        }
    );
    assert_eq!(
        ComparableOutcome::from(&outcomes[1]),
        ComparableOutcome {
            id: "dpl-to-archive".into(),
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
async fn waits_processed_on_deploy_failure() {
    let fixture = Fixture::new().await;

    fixture.seed_for_deploy("dpl-target", &[]).await;

    let mut dpl_wait = make_deployment(
        "dpl-in-cooldown",
        DplTarget::Archived,
        DplActivity::Deployed,
        vec![],
    );
    dpl_wait.set_cooldown(TimeDelta::minutes(60));
    fixture.seed_deployment(&dpl_wait).await;

    let outcomes = fixture.apply().await.unwrap();

    assert_eq!(outcomes.len(), 2);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-target".into(),
            activity: DplActivity::Queued,
            error_status: DplErrStatus::Retrying,
            attempts: 1,
            has_error: true,
            has_wait: true,
            in_cooldown: true,
            transitioned: true,
        }
    );
    assert_eq!(
        ComparableOutcome::from(&outcomes[1]),
        ComparableOutcome {
            id: "dpl-in-cooldown".into(),
            activity: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            attempts: 0,
            has_error: false,
            has_wait: true,
            in_cooldown: true,
            transitioned: false,
        }
    );
}
