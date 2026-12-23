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
async fn apply_error_pushes_retrying_status() {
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
