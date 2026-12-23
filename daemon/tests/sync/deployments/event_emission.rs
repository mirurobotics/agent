// internal crates
use super::*;
use miru_daemon::events::model::{DEPLOYMENT_DEPLOYED, DEPLOYMENT_REMOVED};

#[tokio::test]
async fn deployed_deployment_emits_deployed_event() {
    let fixture = Fixture::new("evt_deployed").await;
    let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    fixture.sync().await.unwrap();

    let events = fixture.event_hub.replay_after(0).await.unwrap();
    assert_eq!(events.len(), 1, "should emit exactly 1 event");
    assert_eq!(events[0].event_type, DEPLOYMENT_DEPLOYED);
    assert_eq!(events[0].data["deployment_id"], "dpl_1");
    assert_eq!(events[0].data["activity_status"], "deployed");
}

#[tokio::test]
async fn archived_deployment_emits_removed_event() {
    let fixture = Fixture::new("evt_archived").await;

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

    let events = fixture.event_hub.replay_after(0).await.unwrap();
    assert_eq!(events.len(), 1, "should emit exactly 1 event");
    assert_eq!(events[0].event_type, DEPLOYMENT_REMOVED);
    assert_eq!(events[0].data["deployment_id"], "dpl_1");
    assert_eq!(events[0].data["activity_status"], "archived");
}

#[tokio::test]
async fn non_actionable_deployment_emits_no_events() {
    let fixture = Fixture::new("evt_non_actionable").await;

    let future_cooldown = Utc::now() + chrono::TimeDelta::seconds(3600);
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

    let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    fixture.sync().await.unwrap();

    let events = fixture.event_hub.replay_after(0).await.unwrap();
    assert!(
        events.is_empty(),
        "non-actionable deployment should emit no events"
    );
}

#[tokio::test]
async fn failed_apply_emits_no_events() {
    let fixture = Fixture::new("evt_failed_apply").await;

    let dpl_1 = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    let dpl_2 = make_deployment("dpl_2", cfg_inst_args(&fixture, &["cfg_inst_2"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![dpl_1.clone(), dpl_2.clone()]));

    let _ = fixture.sync().await;

    let events = fixture.event_hub.replay_after(0).await.unwrap();
    assert!(
        events.is_empty(),
        "failed apply should emit no events, got {} events",
        events.len()
    );
}

#[tokio::test]
async fn deployed_event_data_includes_timestamps() {
    let fixture = Fixture::new("evt_timestamps").await;
    let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    fixture.sync().await.unwrap();

    let events = fixture.event_hub.replay_after(0).await.unwrap();
    assert_eq!(events.len(), 1);

    assert!(
        events[0].data["deployed_at"].is_string(),
        "deployed_at should be a string timestamp, got: {}",
        events[0].data["deployed_at"]
    );
    assert_eq!(events[0].data["target_status"], "deployed");
}

#[tokio::test]
async fn multiple_deployments_emit_multiple_events() {
    let fixture = Fixture::new("evt_multi").await;

    let seeded = models::Deployment {
        id: "dpl_2".to_string(),
        activity_status: DplActivity::Deployed,
        error_status: DplErrStatus::None,
        target_status: DplTarget::Deployed,
        config_instance_ids: vec!["cfg_inst_2".to_string()],
        ..Default::default()
    };
    fixture.seed_deployment(seeded).await;
    fixture.seed_cfg_inst_content("cfg_inst_2").await;

    let dpl_deploy = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    let dpl_archive = make_archived_dpl("dpl_2", cfg_inst_args(&fixture, &["cfg_inst_2"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![dpl_deploy.clone(), dpl_archive.clone()]));

    fixture.sync().await.unwrap();

    let events = fixture.event_hub.replay_after(0).await.unwrap();
    assert_eq!(events.len(), 2, "should emit 2 events");

    let types: Vec<&str> = events
        .iter()
        .map(|event| event.event_type.as_str())
        .collect();
    assert!(
        types.contains(&DEPLOYMENT_DEPLOYED),
        "should contain deployed event"
    );
    assert!(
        types.contains(&DEPLOYMENT_REMOVED),
        "should contain removed event"
    );
}

#[tokio::test]
async fn steady_state_deployment_emits_no_events() {
    let fixture = Fixture::new("evt_steady_state").await;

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

    let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    fixture.sync().await.unwrap();

    let events = fixture.event_hub.replay_after(0).await.unwrap();
    assert!(
        events.is_empty(),
        "steady-state deployment should emit no events, got {} events",
        events.len()
    );
}
