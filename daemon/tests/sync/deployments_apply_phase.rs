// internal crates
use super::*;
use miru_daemon::deploy::errors::DeployErr;

#[tokio::test]
async fn deploy_queued_deployment() {
    let fixture = Fixture::new("apply_deploy_queued").await;
    let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    fixture.sync().await.unwrap();

    let cached = read_deployment(&fixture.deployment_stor, "dpl_1").await;
    assert_eq!(cached.activity_status, DplActivity::Deployed);
    assert_eq!(cached.error_status, DplErrStatus::None);
}

#[tokio::test]
async fn archive_queued_deployment() {
    let fixture = Fixture::new("apply_archive_queued").await;
    let backend_dep = make_archived_dpl("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    fixture.sync().await.unwrap();

    let cached = read_deployment(&fixture.deployment_stor, "dpl_1").await;
    assert_eq!(cached.activity_status, DplActivity::Archived);
    assert_eq!(cached.error_status, DplErrStatus::None);
}

#[tokio::test]
async fn sync_returns_wait_for_deployment_in_cooldown() {
    let fixture = Fixture::new("sync_wait_cooldown").await;

    let future_cooldown = Utc::now() + TimeDelta::seconds(30);
    let seeded = models::Deployment {
        id: "dpl_1".to_string(),
        activity_status: DplActivity::Queued,
        error_status: DplErrStatus::Retrying,
        target_status: DplTarget::Deployed,
        config_instance_ids: vec!["cfg_inst_1".to_string()],
        cooldown_ends_at: future_cooldown,
        ..Default::default()
    };
    fixture.seed_deployment(seeded).await;

    fixture.seed_cfg_inst_content("cfg_inst_1").await;

    let backend_dep = make_deployment(
        "dpl_1",
        cfg_inst_args(&fixture, &["cfg_inst_1", "cfg_inst_2"]),
    );
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    let result = fixture.sync().await;
    let wait = result.unwrap();
    assert!(
        wait.is_some(),
        "should return Some(wait) for deployment in cooldown"
    );
    assert!(wait.unwrap() > TimeDelta::zero(), "wait should be positive");
}

#[tokio::test]
async fn multiple_deployments_min_wait_returned() {
    let fixture = Fixture::new("sync_min_wait").await;

    let cooldown_a = Utc::now() + TimeDelta::seconds(30);
    let seeded_a = models::Deployment {
        id: "dpl_a".to_string(),
        activity_status: DplActivity::Queued,
        error_status: DplErrStatus::Retrying,
        target_status: DplTarget::Deployed,
        config_instance_ids: vec!["cfg_inst_a".to_string()],
        cooldown_ends_at: cooldown_a,
        ..Default::default()
    };
    fixture.seed_deployment(seeded_a).await;

    let cooldown_b = Utc::now() + TimeDelta::seconds(120);
    let seeded_b = models::Deployment {
        id: "dpl_b".to_string(),
        activity_status: DplActivity::Deployed,
        error_status: DplErrStatus::Retrying,
        target_status: DplTarget::Archived,
        config_instance_ids: vec!["cfg_inst_b".to_string()],
        cooldown_ends_at: cooldown_b,
        ..Default::default()
    };
    fixture.seed_deployment(seeded_b).await;

    fixture.seed_cfg_inst_content("cfg_inst_a").await;
    fixture.seed_cfg_inst_content("cfg_inst_b").await;

    let backend_a = make_deployment("dpl_a", cfg_inst_args(&fixture, &["cfg_inst_a"]));
    let backend_b = make_archived_dpl("dpl_b", cfg_inst_args(&fixture, &["cfg_inst_b"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_a.clone(), backend_b.clone()]));

    let result = fixture.sync().await;
    let wait = result.unwrap();
    assert!(
        wait.is_some(),
        "should return Some(wait) when deployments are in cooldown"
    );
    let wait = wait.unwrap();
    assert!(
        wait <= TimeDelta::seconds(31),
        "wait should be ~30s (the minimum), got: {wait}"
    );
    assert!(wait > TimeDelta::zero(), "wait should be positive");
}

#[tokio::test]
async fn conflicting_deployments() {
    let fixture = Fixture::new("apply_conflicting").await;
    let dpl_1 = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    let dpl_2 = make_deployment("dpl_2", cfg_inst_args(&fixture, &["cfg_inst_2"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![dpl_1.clone(), dpl_2.clone()]));

    let err = fixture.sync().await.unwrap_err();
    let has_conflict = matches!(
        &err,
        SyncErr::SyncErrors(sync_errs) if sync_errs.errors.iter().any(|err|
            matches!(err, SyncErr::DeployErr(deploy_err) if matches!(deploy_err.as_ref(), DeployErr::ConflictingDeployments(_)))
        )
    );
    assert!(
        has_conflict,
        "expected ConflictingDeployments error, got: {err:?}"
    );
}

#[tokio::test]
async fn content_missing_triggers_retrying() {
    let fixture = Fixture::new("apply_content_missing").await;
    let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
    fixture
        .http_client
        .set_get_cfg_inst_content(|_id| Err(app_err()));

    fixture.sync().await.unwrap_err();

    let cached = read_deployment(&fixture.deployment_stor, "dpl_1").await;
    assert_eq!(
        cached.error_status,
        DplErrStatus::Retrying,
        "FSM should transition to Retrying on deploy error"
    );
    assert!(cached.attempts > 0, "attempts should be bumped");
    assert!(
        cached.cooldown_ends_at > DateTime::<Utc>::UNIX_EPOCH,
        "cooldown should be set"
    );
}

#[tokio::test]
async fn apply_error_does_not_fail_sync() {
    let fixture = Fixture::new("apply_err_no_sync_err").await;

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

    let result = fixture.sync().await;
    assert!(result.is_ok(), "sync should succeed despite apply error");

    let cached = read_deployment(&fixture.deployment_stor, "dpl_bad").await;
    assert_eq!(cached.error_status, DplErrStatus::Retrying);
    assert!(cached.attempts > 0, "attempts should be bumped");
}

#[tokio::test]
async fn apply_error_still_pushes_retrying_status() {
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
