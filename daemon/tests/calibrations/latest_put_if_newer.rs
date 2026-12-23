// internal crates
use super::*;

#[tokio::test]
async fn put_if_newer_puts_a_new_key_or_a_later_report() {
    let fixture = Fixture::new().await;
    let old = reported("arm", None, None);
    let later = reported_after(&old, 1);
    let leg = reported("leg", None, None);
    put_all(&fixture.store, &[&old]).await;

    assert!(fixture
        .store
        .put_if_newer(later.clone(), DATA)
        .await
        .unwrap());
    assert!(fixture.store.put_if_newer(leg.clone(), DATA).await.unwrap());

    assert_eq!(fixture.entries().await, [later, leg]);
}

#[tokio::test]
async fn put_if_newer_keeps_an_entry_as_new_or_newer() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm]).await;

    for secs in [0, -1] {
        let candidate = reported_after(&arm, secs);
        assert!(
            !fixture.store.put_if_newer(candidate, DATA).await.unwrap(),
            "{secs}"
        );
    }

    assert_eq!(fixture.entries().await, std::slice::from_ref(&arm));
    assert_eq!(fixture.content_ids().await, [arm.report_id]);
}

#[tokio::test]
async fn put_if_newer_keeps_a_newer_entry_of_another_split() {
    let fixture = Fixture::new().await;
    let split = reported("arm", Some("left"), None);
    let joined = ReportMetadata {
        component: "arm-left".to_string(),
        role: None,
        ..reported_after(&split, 1)
    };
    put_all(&fixture.store, &[&joined]).await;

    assert!(!fixture.store.put_if_newer(split, DATA).await.unwrap());

    assert_eq!(fixture.entries().await, std::slice::from_ref(&joined));
    assert_eq!(fixture.content_ids().await, [joined.report_id]);
}

#[tokio::test]
async fn put_if_newer_rejects_a_new_key_at_capacity() {
    let fixture = Fixture::with_capacity(1).await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm]).await;

    let err = fixture
        .store
        .put_if_newer(reported("leg", None, None), DATA)
        .await
        .unwrap_err();

    assert!(matches!(err, CalibrationsErr::StoreFullErr(_)), "{err:?}");
    assert_eq!(fixture.entries().await, [arm]);
}

#[tokio::test]
async fn put_if_newer_checks_and_puts_in_one_command() {
    let fixture = Fixture::new().await;
    let old = reported("arm", None, None);
    let later = reported_after(&old, 1);

    let (put_old, put_later) = tokio::join!(
        fixture.store.put_if_newer(old, DATA),
        fixture.store.put(later.clone(), DATA),
    );

    assert!(put_old.unwrap());
    put_later.unwrap();
    assert_eq!(fixture.entries().await, [later]);
}
