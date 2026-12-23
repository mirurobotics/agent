// internal crates
use super::*;

#[tokio::test]
async fn put_rejects_only_a_new_key_at_capacity() {
    let fixture = Fixture::with_capacity(2).await;
    let arm = reported("arm", None, None);
    let leg = reported("leg", None, None);
    put_all(&fixture.store, &[&arm, &leg]).await;

    let new_arm = newer(&arm);
    let existing_key = fixture.store.put(new_arm.clone(), DATA).await;
    let new_key = fixture.store.put(reported("hand", None, None), DATA).await;

    assert!(existing_key.is_ok(), "{existing_key:?}");
    let err = new_key.unwrap_err();
    assert!(matches!(err, CalibrationsErr::StoreFullErr(_)), "{err:?}");
    let mut content_ids = vec![new_arm.report_id, leg.report_id];
    content_ids.sort();
    assert_eq!(fixture.content_ids().await, content_ids);
    assert_eq!(fixture.entries().await, [new_arm, leg]);
}

#[tokio::test]
async fn put_adds_an_entry_and_its_content() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);

    fixture.store.put(arm.clone(), DATA).await.unwrap();

    assert_eq!(fixture.entries().await, std::slice::from_ref(&arm));
    assert_eq!(fixture.content_ids().await, [arm.report_id]);
}

// newer agents must read this shape
#[tokio::test]
async fn put_writes_the_index_as_an_object_of_entries() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);

    fixture.store.put(arm.clone(), DATA).await.unwrap();

    let index: serde_json::Value = files::read_json(&fixture.layout.index()).await.unwrap();
    let expected = serde_json::json!({ "entries": [arm] });
    assert_eq!(index, expected);
}

#[tokio::test]
async fn put_replaces_the_keys_entry_and_deletes_content() {
    let fixture = Fixture::new().await;
    let old = reported("arm", None, None);
    let new = newer(&old);
    put_all(&fixture.store, &[&old]).await;

    fixture.store.put(new.clone(), DATA).await.unwrap();

    assert_eq!(fixture.entries().await, std::slice::from_ref(&new));
    assert_eq!(fixture.content_ids().await, [new.report_id]);
}

#[tokio::test]
async fn put_replaces_the_entry_of_another_split_of_its_key() {
    let fixture = Fixture::new().await;
    let split = reported("arm", Some("left"), None);
    let joined = ReportMetadata {
        component: "arm-left".to_string(),
        role: None,
        ..newer(&split)
    };
    put_all(&fixture.store, &[&split]).await;

    fixture.store.put(joined.clone(), DATA).await.unwrap();

    assert_eq!(fixture.entries().await, std::slice::from_ref(&joined));
    assert_eq!(fixture.content_ids().await, [joined.report_id]);
}

#[tokio::test]
async fn putting_the_same_report_again_keeps_its_content() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);

    put_all(&fixture.store, &[&arm, &arm]).await;

    assert_eq!(fixture.entries().await, std::slice::from_ref(&arm));
    assert_eq!(fixture.store.get(arm.report_id).await.unwrap().data, DATA);
}

#[tokio::test]
async fn role_and_aspect_are_part_of_the_key() {
    let fixture = Fixture::new().await;
    let bare = reported("arm", None, None);
    let with_role = reported("arm", Some("left"), None);
    let with_aspect = reported("arm", None, Some("pose"));

    put_all(&fixture.store, &[&bare, &with_role, &with_aspect]).await;

    assert_eq!(fixture.entries().await, [bare, with_role, with_aspect]);
}

#[tokio::test]
async fn put_changes_nothing_if_content_is_unwritable() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    test_dirs::block_with_file(&fixture.layout.contents()).await;

    let err = fixture.store.put(arm, DATA).await.unwrap_err();

    assert!(matches!(err, CalibrationsErr::FileSysErr(_)), "{err:?}");
    assert!(fixture.entries().await.is_empty());
}

#[tokio::test]
async fn put_keeps_replaced_entry_if_content_is_unwritable() {
    let fixture = Fixture::new().await;
    let old = reported("arm", None, None);
    let new = newer(&old);
    put_all(&fixture.store, &[&old]).await;
    fixture.block_content(new.report_id).await;

    let err = fixture.store.put(new, DATA).await.unwrap_err();

    assert!(matches!(err, CalibrationsErr::FileSysErr(_)), "{err:?}");
    assert_eq!(fixture.entries().await, std::slice::from_ref(&old));
    assert!(fixture.content_ids().await.contains(&old.report_id));
}

#[tokio::test]
async fn put_succeeds_if_replaced_content_is_undeletable() {
    let fixture = Fixture::new().await;
    let old = reported("arm", None, None);
    let new = newer(&old);
    put_all(&fixture.store, &[&old]).await;
    fixture.block_content(old.report_id).await;

    fixture.store.put(new.clone(), DATA).await.unwrap();

    assert_eq!(fixture.entries().await, [new]);
}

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
