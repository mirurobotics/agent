// internal crates
use super::*;

#[tokio::test]
async fn double_sync_does_not_duplicate_stores() {
    let fixture = Fixture::new("sync_idempotent").await;
    let dpl = make_deployment_with_release(
        "dpl_1",
        cfg_inst_args(&fixture, &["cfg_inst_1"]),
        "rel_1",
        Some("gc_1"),
    );
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![dpl.clone()]));
    fixture
        .http_client
        .set_get_cfg_inst_content(|_id| Ok("content".to_string()));

    fixture.sync().await.unwrap();
    assert_deployment_stored(&fixture.deployment_stor, "dpl_1").await;
    assert_cfg_inst_stored(&fixture.cfg_inst_stor, "cfg_inst_1").await;
    assert_release_stored(&fixture.release_stor, "rel_1").await;
    assert_git_commit_stored(&fixture.git_commit_stor, "gc_1").await;

    fixture.sync().await.unwrap();

    let dpls = fixture.deployment_stor.values().await.unwrap();
    assert_eq!(dpls.len(), 1, "deployments should not duplicate");

    let cis = fixture.cfg_inst_stor.values().await.unwrap();
    assert_eq!(cis.len(), 1, "config instances should not duplicate");

    let rls = fixture.release_stor.values().await.unwrap();
    assert_eq!(rls.len(), 1, "releases should not duplicate");

    let gcs = fixture.git_commit_stor.values().await.unwrap();
    assert_eq!(gcs.len(), 1, "git commits should not duplicate");
}

#[tokio::test]
async fn double_sync_does_not_duplicate_events() {
    let fixture = Fixture::new("sync_idempotent_events").await;
    let dpl = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![dpl.clone()]));

    fixture.sync().await.unwrap();
    let events_after_first = fixture.event_hub.replay_after(0).await.unwrap();
    assert_eq!(
        events_after_first.len(),
        1,
        "first sync should emit exactly 1 event"
    );

    fixture.sync().await.unwrap();
    let events_after_second = fixture.event_hub.replay_after(0).await.unwrap();
    assert_eq!(
        events_after_second.len(),
        1,
        "second sync should NOT emit another event, got {} total",
        events_after_second.len()
    );
}
