// internal crates
use super::*;

#[tokio::test]
async fn list_sorts_by_key() {
    let fixture = Fixture::new().await;
    let sorted = [
        reported("arm", None, None),
        reported("arm", Some("left"), None),
        reported("arm", Some("left"), Some("offset")),
        reported("arm", Some("left"), Some("pose")),
        reported("arm", None, Some("pose")),
        reported("arm", Some("right"), None),
        reported("leg", None, None),
    ];
    let shuffled = [4, 0, 6, 2, 5, 1, 3].map(|i| &sorted[i]);
    put_all(&fixture.store, &shuffled).await;

    let entries = fixture.store.list(&Filter::default()).await.unwrap();

    assert_eq!(entries, sorted);
}

#[tokio::test]
async fn list_filters_by_component_role_and_aspect() {
    let fixture = Fixture::new().await;
    let matched = reported("arm", Some("left"), Some("pose"));
    let other_component = reported("leg", Some("left"), Some("pose"));
    let other_role = reported("arm", Some("right"), Some("pose"));
    let other_aspect = reported("arm", Some("left"), Some("offset"));
    let bare = reported("arm", None, None);
    let role_only = reported("arm", Some("left"), None);
    let aspect_only = reported("arm", None, Some("pose"));
    let reports = [
        &matched,
        &other_component,
        &other_role,
        &other_aspect,
        &bare,
        &role_only,
        &aspect_only,
    ];
    put_all(&fixture.store, &reports).await;
    let cases = [
        (
            Filter {
                legacy_component: vec!["arm".to_string(), "wrist".to_string()],
                role: vec![Some("left".to_string())],
                aspect: vec![Some("pose".to_string())],
                component: vec![],
            },
            &matched,
        ),
        (
            Filter {
                role: vec![None],
                aspect: vec![None],
                ..Filter::default()
            },
            &bare,
        ),
    ];

    for (filter, want) in cases {
        let entries = fixture.store.list(&filter).await.unwrap();
        assert_eq!(entries, std::slice::from_ref(want), "{filter:?}");
    }
}

#[tokio::test]
async fn list_filters_by_component() {
    let fixture = Fixture::new().await;
    let bare = reported("arm", None, None);
    let with_role = reported("arm", Some("left"), None);
    put_all(&fixture.store, &[&bare, &with_role]).await;
    let cases = [("arm-left", &with_role), ("arm", &bare)];

    for (key, want) in cases {
        let filter = Filter {
            component: vec![key.to_string()],
            ..Filter::default()
        };
        let entries = fixture.store.list(&filter).await.unwrap();
        assert_eq!(entries, std::slice::from_ref(want), "{filter:?}");
    }
}

// The index is a directory until 10 ms, between the first read and the first
// retry at 50 ms. Time is paused, so the order is fixed.
#[tokio::test(start_paused = true)]
async fn list_retries_an_index_read_that_fails_for_a_moment() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm]).await;
    let index = fixture.layout.index();
    let saved = files::read_string(&index).await.unwrap();
    test_files::block_with_dir(&index).await;

    let fixer = tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        tokio::fs::remove_dir(index.path()).await.unwrap();
        files::write_string(&index, &saved, WriteOptions::OVERWRITE_ATOMIC)
            .await
            .unwrap();
    });

    let entries = fixture.store.list(&Filter::default()).await.unwrap();
    fixer.await.unwrap();
    assert_eq!(entries, [arm]);
}
