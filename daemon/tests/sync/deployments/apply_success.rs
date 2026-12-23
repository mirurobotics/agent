// internal crates
use super::*;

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
