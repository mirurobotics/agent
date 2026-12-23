// internal crates
use super::*;

#[tokio::test]
async fn stores_deployment_and_config_instances() {
    let fixture = Fixture::new("stores_deployment_and_config_instances").await;
    let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1", "cfg_inst_2"]);
    let backend_dep = make_deployment("dpl_1", cfg_inst_args);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    fixture.sync().await.unwrap();

    assert_deployment_stored(&fixture.deployment_stor, "dpl_1").await;
    assert_cfg_inst_stored(&fixture.cfg_inst_stor, "cfg_inst_1").await;
    assert_cfg_inst_stored(&fixture.cfg_inst_stor, "cfg_inst_2").await;
}

#[tokio::test]
async fn stores_multiple_deployments() {
    let fixture = Fixture::new("stores_multiple_deployments").await;
    let cfg_inst_args_1 = cfg_inst_args(&fixture, &["cfg_inst_a", "cfg_inst_c"]);
    let dpl_1 = make_deployment("dpl_1", cfg_inst_args_1);
    let cfg_inst_args_2 = cfg_inst_args(&fixture, &["cfg_inst_b", "cfg_inst_d"]);
    let dpl_2 = make_archived_dpl("dpl_2", cfg_inst_args_2);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![dpl_1.clone(), dpl_2.clone()]));
    fixture.sync().await.unwrap();

    assert_deployment_stored(&fixture.deployment_stor, "dpl_1").await;
    assert_deployment_stored(&fixture.deployment_stor, "dpl_2").await;

    assert_cfg_inst_stored(&fixture.cfg_inst_stor, "cfg_inst_a").await;
    assert_cfg_inst_stored(&fixture.cfg_inst_stor, "cfg_inst_b").await;
    assert_cfg_inst_stored(&fixture.cfg_inst_stor, "cfg_inst_c").await;
    assert_cfg_inst_stored(&fixture.cfg_inst_stor, "cfg_inst_d").await;
}

#[tokio::test]
async fn stores_release_and_git_commit_from_expansion() {
    let fixture = Fixture::new("sync_release_gc").await;
    let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1"]);
    let dpl = make_deployment_with_release("dpl_1", cfg_inst_args, "rel_1", Some("gc_1"));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![dpl.clone()]));

    fixture.sync().await.unwrap();

    assert_deployment_stored(&fixture.deployment_stor, "dpl_1").await;
    assert_release_stored(&fixture.release_stor, "rel_1").await;
    assert_git_commit_stored(&fixture.git_commit_stor, "gc_1").await;
}

#[tokio::test]
async fn stores_file_rules_from_expanded_release() {
    let fixture = Fixture::new("sync_file_rules").await;
    let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1"]);
    let dpl = make_dpl_with_file_rules("dpl_1", cfg_inst_args, &["upl_rule_1", "upl_rule_2"]);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![dpl.clone()]));

    fixture.sync().await.unwrap();

    assert_deployment_stored(&fixture.deployment_stor, "dpl_1").await;
    assert_file_rule_stored(&fixture.file_rule_stor, "upl_rule_1").await;
    assert_file_rule_stored(&fixture.file_rule_stor, "upl_rule_2").await;
}

#[tokio::test]
async fn populates_release_file_rule_ids() {
    let fixture = Fixture::new("sync_release_file_rule_ids").await;
    let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1"]);
    let dpl = make_dpl_with_file_rules("dpl_1", cfg_inst_args, &["upl_rule_1", "upl_rule_2"]);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![dpl.clone()]));

    fixture.sync().await.unwrap();

    let release = read_release(&fixture.release_stor, "dpl_1_rel").await;
    assert_eq!(
        release.file_rule_ids,
        vec!["upl_rule_1".to_string(), "upl_rule_2".to_string()]
    );
}

#[tokio::test]
async fn stores_release_without_git_commit() {
    let fixture = Fixture::new("sync_release_no_gc").await;
    let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1"]);
    let dpl = make_deployment_with_release("dpl_1", cfg_inst_args, "rel_2", None);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![dpl.clone()]));

    fixture.sync().await.unwrap();

    assert_deployment_stored(&fixture.deployment_stor, "dpl_1").await;
    assert_release_stored(&fixture.release_stor, "rel_2").await;

    let git_commits = fixture.git_commit_stor.values().await.unwrap();
    assert!(git_commits.is_empty(), "no git commit should be stored");
}

#[tokio::test]
async fn merge_preserves_agent_fields() {
    let fixture = Fixture::new("sync_merge").await;

    let future_cooldown = Utc::now() + chrono::TimeDelta::seconds(3600);
    let seeded = models::Deployment {
        id: "dpl_1".to_string(),
        activity_status: DplActivity::Deployed,
        error_status: DplErrStatus::None,
        target_status: DplTarget::Deployed,
        created_at: DateTime::<Utc>::UNIX_EPOCH,
        config_instance_ids: vec!["cfg_inst_1".to_string()],
        attempts: 5,
        cooldown_ends_at: future_cooldown,
        ..Default::default()
    };
    fixture.seed_deployment(seeded.clone()).await;

    let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1", "cfg_inst_2"]);
    let backend_dep = make_deployment("dpl_1", cfg_inst_args);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    fixture.sync().await.unwrap();

    let cached = read_deployment(&fixture.deployment_stor, "dpl_1").await;
    assert_eq!(seeded, cached);
}

#[tokio::test]
async fn pull_preserves_existing_dirty_flag_for_push() {
    let fixture = Fixture::new("pull_preserves_dirty_flag").await;

    let seeded = models::Deployment {
        id: "dpl_1".to_string(),
        activity_status: DplActivity::Staged,
        error_status: DplErrStatus::None,
        target_status: DplTarget::Staged,
        config_instance_ids: vec!["cfg_inst_1".to_string()],
        ..Default::default()
    };
    fixture
        .deployment_stor
        .write("dpl_1".to_string(), seeded, |_, _| true, Overwrite::Allow)
        .await
        .unwrap();

    let backend_dep = BackendDeployment {
        activity_status: BackendActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_STAGED,
        target_status: BackendTargetStatus::DEPLOYMENT_TARGET_STATUS_STAGED,
        ..make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]))
    };
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    fixture.sync().await.unwrap();

    assert_eq!(
        fixture.http_client.call_count(Call::UpdateDeployment),
        1,
        "a Staged/Staged deployment is pushed only if the pull keeps its dirty flag"
    );
}

#[tokio::test]
async fn fetches_content_individually() {
    let fixture = Fixture::new("sync_content_individual").await;
    let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1", "cfg_inst_2"]);
    let backend_dep = make_deployment("dpl_1", cfg_inst_args);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
    fixture.http_client.set_get_cfg_inst_content(|id| match id {
        "cfg_inst_1" => Ok(r#"{"alpha": true}"#.to_string()),
        "cfg_inst_2" => Ok("beta: yes".to_string()),
        other => panic!("unexpected config instance id: {other}"),
    });

    fixture.sync().await.unwrap();

    let content_1 = read_content(&fixture.cfg_inst_content_stor, "cfg_inst_1").await;
    assert_eq!(content_1, r#"{"alpha": true}"#);

    let content_2 = read_content(&fixture.cfg_inst_content_stor, "cfg_inst_2").await;
    assert_eq!(content_2, "beta: yes");

    assert_eq!(
        fixture
            .http_client
            .call_count(Call::GetConfigInstanceContent),
        2
    );
}

#[tokio::test]
async fn content_already_cached_skips_fetch() {
    let fixture = Fixture::new("sync_content_cached").await;
    let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1"]);
    let backend_dep = make_deployment("dpl_1", cfg_inst_args);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    fixture
        .cfg_inst_content_stor
        .write(
            "cfg_inst_1".to_string(),
            "old content".to_string(),
            |_, _| false,
            Overwrite::Allow,
        )
        .await
        .unwrap();
    fixture.sync().await.unwrap();

    assert_eq!(
        fixture
            .http_client
            .call_count(Call::GetConfigInstanceContent),
        0,
        "should skip HTTP fetch when content is already cached"
    );

    let content = read_content(&fixture.cfg_inst_content_stor, "cfg_inst_1").await;
    assert_eq!(content, "old content");
}

#[tokio::test]
async fn shared_config_instance_across_deployments() {
    let fixture = Fixture::new("sync_shared_cfg_inst").await;

    let cfg_inst_args = cfg_inst_args(&fixture, &["shared_cfg_inst"]);
    let dpl_1 = make_deployment("dpl_1", cfg_inst_args.clone());
    let dpl_2 = make_archived_dpl("dpl_2", cfg_inst_args);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![dpl_1.clone(), dpl_2.clone()]));
    fixture
        .http_client
        .set_get_cfg_inst_content(|_id| Ok("shared content".to_string()));
    fixture.sync().await.unwrap();

    assert_eq!(
        fixture
            .http_client
            .call_count(Call::GetConfigInstanceContent),
        1,
        "shared config instance content should be fetched only once"
    );

    let content = read_content(&fixture.cfg_inst_content_stor, "shared_cfg_inst").await;
    assert_eq!(content, "shared content");
}
