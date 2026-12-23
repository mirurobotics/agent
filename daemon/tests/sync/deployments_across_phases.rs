// internal crates
use super::*;

#[tokio::test]
async fn target_status_change_triggers_archive() {
    let fixture = Fixture::new("cross_target_archive").await;

    let seeded = models::Deployment {
        id: "dpl_1".to_string(),
        activity_status: DplActivity::Deployed,
        error_status: DplErrStatus::None,
        target_status: DplTarget::Deployed,
        config_instance_ids: vec!["cfg_inst_1".to_string()],
        ..Default::default()
    };
    fixture.seed_deployment(seeded).await;

    fixture.seed_cfg_inst_content("cfg_inst_1").await;

    let backend_dep = make_archived_dpl("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    fixture.sync().await.unwrap();

    let cached = read_deployment(&fixture.deployment_stor, "dpl_1").await;
    assert_eq!(cached.activity_status, DplActivity::Archived);
    assert_eq!(cached.target_status, DplTarget::Archived);
    assert_eq!(cached.error_status, DplErrStatus::None);

    assert_eq!(fixture.http_client.call_count(Call::UpdateDeployment), 1);

    let bodies = push_bodies(&fixture.http_client.requests());
    assert_eq!(bodies.len(), 1);
    assert_eq!(
        bodies[0].activity_status,
        Some(BackendActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_ARCHIVED)
    );
    assert_eq!(
        bodies[0].error_status,
        Some(BackendErrorStatus::DEPLOYMENT_ERROR_STATUS_NONE)
    );
}

#[tokio::test]
async fn recovery_clears_error_status_and_pushes() {
    let fixture = Fixture::new("cross_recovery_push").await;

    let seeded = models::Deployment {
        id: "dpl_1".to_string(),
        activity_status: DplActivity::Queued,
        error_status: DplErrStatus::Retrying,
        target_status: DplTarget::Deployed,
        config_instance_ids: vec!["cfg_inst_1".to_string()],
        release_id: "dpl_1_rel".to_string(),
        attempts: 3,
        ..Default::default()
    };
    fixture.seed_deployment(seeded).await;

    fixture.seed_cfg_inst_content("cfg_inst_1").await;

    let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    fixture.sync().await.unwrap();

    let cached = read_deployment(&fixture.deployment_stor, "dpl_1").await;
    assert_eq!(cached.activity_status, DplActivity::Deployed);
    assert_eq!(cached.error_status, DplErrStatus::None);
    assert_eq!(cached.attempts, 0);

    assert_eq!(fixture.http_client.call_count(Call::UpdateDeployment), 1);

    let bodies = push_bodies(&fixture.http_client.requests());
    assert_eq!(bodies.len(), 1);
    assert_eq!(
        bodies[0].activity_status,
        Some(BackendActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_DEPLOYED)
    );
    assert_eq!(
        bodies[0].error_status,
        Some(BackendErrorStatus::DEPLOYMENT_ERROR_STATUS_NONE)
    );
}

#[tokio::test]
async fn content_fetch_error_pushes_retrying_status() {
    let fixture = Fixture::new("cross_error_retrying_push").await;

    let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    fixture
        .http_client
        .set_get_cfg_inst_content(|_id| Err(app_err()));

    fixture.sync().await.unwrap_err();

    let cached = read_deployment(&fixture.deployment_stor, "dpl_1").await;
    assert_eq!(cached.error_status, DplErrStatus::Retrying);
    assert!(cached.attempts > 0, "attempts should be bumped");

    assert_eq!(fixture.http_client.call_count(Call::UpdateDeployment), 1);

    let bodies = push_bodies(&fixture.http_client.requests());
    assert_eq!(bodies.len(), 1);
    assert_eq!(
        bodies[0].activity_status,
        Some(BackendActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_QUEUED)
    );
    assert_eq!(
        bodies[0].error_status,
        Some(BackendErrorStatus::DEPLOYMENT_ERROR_STATUS_RETRYING)
    );
}

#[tokio::test]
async fn file_write_error_pushes_retrying_status() {
    let fixture = Fixture::new("apply_err_push_status").await;

    let bad_cfg = vec![CfgInstArgs {
        id: "cfg_inst_bad".to_string(),
        filepath: "/nonexistent/dir/file.json".to_string(),
    }];
    let backend_dep = make_deployment("dpl_bad", bad_cfg);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
    fixture
        .http_client
        .set_get_cfg_inst_content(|_id| Ok(r#"{"key":"val"}"#.to_string()));

    fixture.sync().await.unwrap();

    let bodies = push_bodies(&fixture.http_client.requests());
    assert_eq!(bodies.len(), 1);
    assert_eq!(
        bodies[0].error_status,
        Some(BackendErrorStatus::DEPLOYMENT_ERROR_STATUS_RETRYING)
    );
}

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
