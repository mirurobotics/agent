// internal crates
use super::*;

#[tokio::test]
async fn invalidate_marks_the_entry_and_returns_it() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm]).await;
    let invalidated_at = received_at() + TimeDelta::hours(1);

    let invalidated = fixture
        .store
        .invalidate(arm.report_id, invalidated_at)
        .await
        .unwrap();

    let expected = ReportMetadata {
        invalidated_at: Some(invalidated_at),
        ..arm
    };
    assert_eq!(invalidated, expected);
    assert_eq!(
        fixture
            .reopen()
            .await
            .list(&Filter::default())
            .await
            .unwrap(),
        [expected]
    );
}

#[tokio::test]
async fn invalidate_keeps_the_first_invalidation() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm]).await;
    let first = fixture
        .store
        .invalidate(arm.report_id, received_at())
        .await
        .unwrap();

    let second = fixture
        .store
        .invalidate(arm.report_id, received_at() + TimeDelta::hours(1))
        .await
        .unwrap();

    assert_eq!(second, first);
    assert_eq!(fixture.entries().await, [first]);
}

#[tokio::test]
async fn invalidate_is_not_found_for_replaced_or_unknown() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm, &newer(&arm)]).await;

    for report_id in [arm.report_id, Uuid::new_v4()] {
        let err = fixture
            .store
            .invalidate(report_id, received_at())
            .await
            .unwrap_err();
        assert!(matches!(err, CalibrationsErr::NotFoundErr(_)), "{err:?}");
    }
}

#[tokio::test]
async fn a_newer_report_replaces_an_invalidated_entry() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm]).await;
    fixture
        .store
        .invalidate(arm.report_id, received_at())
        .await
        .unwrap();
    let replacement = newer(&arm);

    put_all(&fixture.store, &[&replacement]).await;

    assert_eq!(fixture.entries().await, [replacement]);
}
