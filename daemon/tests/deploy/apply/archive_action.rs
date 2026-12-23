// internal crates
use super::*;

#[tokio::test]
async fn staged_target_queued_activity() {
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
async fn archived_target_queued_activity() {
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
async fn archived_target_drifted_activity() {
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
async fn archived_target_staged_activity() {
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
