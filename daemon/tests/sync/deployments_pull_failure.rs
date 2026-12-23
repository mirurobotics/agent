// internal crates
use super::*;

#[tokio::test]
async fn cfg_inst_not_expanded_error() {
    let fixture = Fixture::new("cfg_insts_not_expanded_error").await;
    let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1", "cfg_inst_2"]);
    let unexpanded = BackendDeployment {
        config_instances: None,
        ..make_deployment("dpl_1", cfg_inst_args)
    };
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![unexpanded.clone()]));

    let err = fixture.sync().await.unwrap_err();
    let is_unexpanded = matches!(err, SyncErr::CfgInstsNotExpanded(_))
        || matches!(
            &err,
            SyncErr::SyncErrors(sync_errs) if sync_errs.errors.iter().any(|err| matches!(err, SyncErr::CfgInstsNotExpanded(_)))
        );
    assert!(
        is_unexpanded,
        "expected CfgInstsNotExpanded (or SyncErrors containing it), got: {err:?}"
    );
}

#[tokio::test]
async fn file_rules_not_expanded_error() {
    let fixture = Fixture::new("file_rules_not_expanded_error").await;
    let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1"]);
    let mut unexpanded = make_deployment_with_release("dpl_1", cfg_inst_args, "rel_1", None);
    unexpanded.release.as_mut().unwrap().file_rules = None;
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![unexpanded.clone()]));

    let err = fixture.sync().await.unwrap_err();
    let is_unexpanded = matches!(err, SyncErr::FileRulesNotExpanded(_))
        || matches!(
            &err,
            SyncErr::SyncErrors(sync_errs) if sync_errs.errors.iter().any(|err| matches!(err, SyncErr::FileRulesNotExpanded(_)))
        );
    assert!(
        is_unexpanded,
        "expected FileRulesNotExpanded (or SyncErrors containing it), got: {err:?}"
    );
}

#[tokio::test]
async fn list_failure_still_pulls_cached_deployment_content() {
    let fixture = Fixture::new("sync_list_fail_cached").await;

    let seeded = models::Deployment {
        id: "dpl_1".to_string(),
        activity_status: DplActivity::Queued,
        error_status: DplErrStatus::None,
        target_status: DplTarget::Deployed,
        config_instance_ids: vec!["cfg_inst_1".to_string()],
        ..Default::default()
    };
    fixture.seed_deployment(seeded).await;

    let cfg_inst_index_entry = models::ConfigInstance {
        id: "cfg_inst_1".to_string(),
        ..Default::default()
    };
    fixture
        .cfg_inst_stor
        .write(
            "cfg_inst_1".to_string(),
            cfg_inst_index_entry,
            |_, _| false,
            Overwrite::Allow,
        )
        .await
        .unwrap();

    fixture
        .http_client
        .set_list_all_deployments(|| Err(app_err()));
    fixture
        .http_client
        .set_get_cfg_inst_content(|_id| Ok("fetched content".to_string()));

    fixture.sync().await.unwrap_err();

    let content = read_content(&fixture.cfg_inst_content_stor, "cfg_inst_1").await;
    assert_eq!(content, "fetched content");
    assert_eq!(
        fixture
            .http_client
            .call_count(Call::GetConfigInstanceContent),
        1
    );
}

#[tokio::test(start_paused = true)]
async fn pull_deployments_retries_on_network_error() {
    let fixture = Fixture::new("sync_retry_pull").await;
    let call_count = AtomicUsize::new(0);
    let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1"]);
    let backend_dep = make_deployment("dpl_1", cfg_inst_args);
    fixture.http_client.set_list_all_deployments(move || {
        let call_index = call_count.fetch_add(1, Ordering::SeqCst);
        if call_index < 2 {
            Err(network_err())
        } else {
            Ok(vec![backend_dep.clone()])
        }
    });

    fixture.sync().await.unwrap();

    assert_eq!(fixture.http_client.call_count(Call::ListDeployments), 3);

    assert_deployment_stored(&fixture.deployment_stor, "dpl_1").await;
}

#[tokio::test]
async fn pull_deployments_no_retry_on_app_error() {
    let fixture = Fixture::new("sync_retry_no_app").await;
    fixture
        .http_client
        .set_list_all_deployments(|| Err(app_err()));

    fixture.sync().await.unwrap_err();
    assert_eq!(fixture.http_client.call_count(Call::ListDeployments), 1);

    assert_deployment_not_stored(&fixture.deployment_stor, "dpl_1").await;
}

#[tokio::test(start_paused = true)]
async fn pull_deployments_exhausts_retries() {
    let fixture = Fixture::new("sync_retry_exhaust").await;
    fixture
        .http_client
        .set_list_all_deployments(|| Err(network_err()));

    let result = fixture.sync().await;
    assert!(result.is_err());

    assert_eq!(
        fixture.http_client.call_count(Call::ListDeployments),
        3,
        "should make 3 total attempts before giving up"
    );
}

#[tokio::test]
async fn content_partial_failure_fetches_remaining() {
    let fixture = Fixture::new("sync_content_partial").await;
    let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1", "cfg_inst_2"]);
    let backend_dep = make_deployment("dpl_1", cfg_inst_args);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
    fixture.http_client.set_get_cfg_inst_content(|id| match id {
        "cfg_inst_1" => Err(app_err()),
        "cfg_inst_2" => Ok("success content".to_string()),
        other => panic!("unexpected config instance id: {other}"),
    });

    let err = fixture.sync().await.unwrap_err();

    assert_content_not_stored(&fixture.cfg_inst_content_stor, "cfg_inst_1").await;
    let content_2 = read_content(&fixture.cfg_inst_content_stor, "cfg_inst_2").await;
    assert_eq!(content_2, "success content");

    assert_eq!(
        fixture
            .http_client
            .call_count(Call::GetConfigInstanceContent),
        2,
        "both content fetches should be attempted"
    );

    assert_num_content_errs(err, 1);
}

#[tokio::test]
async fn content_all_fetches_fail() {
    let fixture = Fixture::new("sync_content_all_fail").await;
    let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1", "cfg_inst_2"]);
    let backend_dep = make_deployment("dpl_1", cfg_inst_args);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
    fixture
        .http_client
        .set_get_cfg_inst_content(|_id| Err(app_err()));

    let err = fixture.sync().await.unwrap_err();

    assert_content_not_stored(&fixture.cfg_inst_content_stor, "cfg_inst_1").await;
    assert_content_not_stored(&fixture.cfg_inst_content_stor, "cfg_inst_2").await;

    assert_eq!(
        fixture
            .http_client
            .call_count(Call::GetConfigInstanceContent),
        2,
        "both content fetches should be attempted"
    );

    assert_num_content_errs(err, 2);
}

fn assert_num_content_errs(err: SyncErr, expected: usize) {
    match err {
        SyncErr::SyncErrors(sync_errs) => {
            let content_err = sync_errs
                .errors
                .iter()
                .find(|err| matches!(err, SyncErr::SyncErrors(_)));
            assert!(content_err.is_some(), "should contain content pull error");
            if let Some(SyncErr::SyncErrors(inner)) = content_err {
                assert_eq!(inner.errors.len(), expected, "content fetch errors");
            }
        }
        other => panic!("expected SyncErrors, got: {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn content_fetches_run_concurrently() {
    let fixture = Fixture::new("sync_content_concurrent").await;
    let ids = ["cfg_inst_1", "cfg_inst_2", "cfg_inst_3", "cfg_inst_4"];
    let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &ids));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
    fixture
        .http_client
        .set_get_cfg_inst_content(|_id| Err(network_err()));

    let start = tokio::time::Instant::now();
    fixture.sync().await.unwrap_err();

    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_secs(3),
        "content fetches should overlap: one at a time takes at least 4s, took {elapsed:?}"
    );
    assert_eq!(
        fixture
            .http_client
            .call_count(Call::GetConfigInstanceContent),
        12,
        "each fetch should make 3 attempts"
    );
}

#[tokio::test]
async fn multiple_deployments_partial_content_failure() {
    let fixture = Fixture::new("sync_multi_dpl_partial").await;
    let cfg_inst_args_1 = cfg_inst_args(&fixture, &["cfg_inst_a"]);
    let cfg_inst_args_2 = cfg_inst_args(&fixture, &["cfg_inst_b"]);
    let dpl_1 = make_archived_dpl("dpl_1", cfg_inst_args_1);
    let dpl_2 = make_deployment("dpl_2", cfg_inst_args_2);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![dpl_1.clone(), dpl_2.clone()]));
    fixture.http_client.set_get_cfg_inst_content(|id| match id {
        "cfg_inst_a" => Err(app_err()),
        "cfg_inst_b" => Ok("b content".to_string()),
        other => panic!("unexpected config instance id: {other}"),
    });

    fixture.sync().await.unwrap_err();

    let content_b = read_content(&fixture.cfg_inst_content_stor, "cfg_inst_b").await;
    assert_eq!(content_b, "b content");

    assert_content_not_stored(&fixture.cfg_inst_content_stor, "cfg_inst_a").await;
}

#[tokio::test]
async fn index_without_content_recovers_on_next_sync() {
    let fixture = Fixture::new("sync_content_recovery").await;
    let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1"]);
    let backend_dep = make_deployment("dpl_1", cfg_inst_args);

    let call_count = std::sync::atomic::AtomicUsize::new(0);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
    fixture.http_client.set_get_cfg_inst_content(move |_id| {
        let call_index = call_count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if call_index == 0 {
            Err(app_err())
        } else {
            Ok("recovered content".to_string())
        }
    });

    fixture.sync().await.unwrap_err();
    assert_content_not_stored(&fixture.cfg_inst_content_stor, "cfg_inst_1").await;

    fixture.sync().await.unwrap();
    let content = read_content(&fixture.cfg_inst_content_stor, "cfg_inst_1").await;
    assert_eq!(content, "recovered content");
}

#[tokio::test]
async fn failure_still_applies_and_pushes() {
    let fixture = Fixture::new("sync_pull_fail_push").await;
    let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1", "cfg_inst_2"]);
    let backend_dep = make_deployment("dpl_1", cfg_inst_args);
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
    fixture
        .http_client
        .set_get_cfg_inst_content(|_id| Err(app_err()));

    let err = fixture.sync().await.unwrap_err();
    assert!(
        matches!(err, SyncErr::SyncErrors(_)),
        "error should be SyncErrors"
    );
    assert!(
        fixture.http_client.call_count(Call::UpdateDeployment) > 0,
        "push should still execute despite pull content failure"
    );
}
