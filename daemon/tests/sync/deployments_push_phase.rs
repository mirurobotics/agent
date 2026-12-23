// internal crates
use super::*;

#[tokio::test]
async fn sends_dirty_deployments() {
    let fixture = Fixture::new("sync_push").await;
    let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    fixture.sync().await.unwrap();
    assert!(
        fixture.http_client.call_count(Call::UpdateDeployment) == 1,
        "push should send UpdateDeployment for dirty deployments"
    );

    fixture.sync().await.unwrap();
    assert!(
        fixture.http_client.call_count(Call::UpdateDeployment) == 1,
        "push should not send UpdateDeployment for clean deployments"
    );
}

#[tokio::test]
async fn successful_push_clears_dirty_flag() {
    let fixture = Fixture::new("sync_push_clears_dirty").await;
    let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    fixture.sync().await.unwrap();

    assert!(
        fixture.dirty_ids().await.is_empty(),
        "deployment should be clean after successful push"
    );
}

#[tokio::test]
async fn error_accumulation() {
    let fixture = Fixture::new("sync_push_err").await;
    let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
    fixture.http_client.set_update_deployment(|| Err(app_err()));

    let err = fixture.sync().await.unwrap_err();
    assert!(
        matches!(err, SyncErr::SyncErrors(_)),
        "error should be SyncErrors"
    );
}

#[tokio::test(start_paused = true)]
async fn retries_on_network_error() {
    let fixture = Fixture::new("push_retry_network").await;
    let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

    let push_count = AtomicUsize::new(0);
    fixture.http_client.set_update_deployment(move || {
        let call_index = push_count.fetch_add(1, Ordering::SeqCst);
        if call_index < 2 {
            Err(network_err())
        } else {
            Ok(BackendDeployment::default())
        }
    });

    fixture.sync().await.unwrap();

    assert_eq!(fixture.http_client.call_count(Call::UpdateDeployment), 3);
}

#[tokio::test]
async fn no_retry_on_app_error() {
    let fixture = Fixture::new("push_no_retry_app").await;
    let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
    fixture.http_client.set_update_deployment(|| Err(app_err()));

    fixture.sync().await.unwrap_err();

    assert_eq!(
        fixture.http_client.call_count(Call::UpdateDeployment),
        1,
        "app errors should not be retried"
    );
}

#[tokio::test(start_paused = true)]
async fn exhausts_retries() {
    let fixture = Fixture::new("push_retry_exhaust").await;
    let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
    fixture
        .http_client
        .set_update_deployment(|| Err(network_err()));

    fixture.sync().await.unwrap_err();

    assert_eq!(
        fixture.http_client.call_count(Call::UpdateDeployment),
        3,
        "should make 3 total attempts before giving up"
    );
}

#[tokio::test(start_paused = true)]
async fn pushes_run_concurrently() {
    let fixture = Fixture::new("push_concurrent").await;
    let dpls = vec![
        make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"])),
        make_archived_dpl("dpl_2", cfg_inst_args(&fixture, &["cfg_inst_2"])),
        make_archived_dpl("dpl_3", cfg_inst_args(&fixture, &["cfg_inst_3"])),
        make_archived_dpl("dpl_4", cfg_inst_args(&fixture, &["cfg_inst_4"])),
    ];
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(dpls.clone()));
    fixture
        .http_client
        .set_update_deployment(|| Err(network_err()));

    let start = tokio::time::Instant::now();
    fixture.sync().await.unwrap_err();

    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_secs(3),
        "pushes should overlap: one at a time takes at least 4s, took {elapsed:?}"
    );
    assert_eq!(
        fixture.http_client.call_count(Call::UpdateDeployment),
        12,
        "each push should make 3 attempts"
    );
}

#[tokio::test]
async fn multiple_deployments_push_partial_failure() {
    let fixture = Fixture::new("push_partial_multi").await;

    let dpl_deploy = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    let dpl_archive = make_archived_dpl("dpl_2", cfg_inst_args(&fixture, &["cfg_inst_2"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![dpl_deploy.clone(), dpl_archive.clone()]));
    fixture
        .http_client
        .set_get_cfg_inst_content(|_id| Ok("{}".to_string()));

    fail_first_push(&fixture.http_client);

    fixture.sync().await.unwrap_err();
    assert_eq!(
        fixture.http_client.call_count(Call::UpdateDeployment),
        2,
        "both deployments should attempt push"
    );

    assert_eq!(
        fixture.dirty_ids().await.len(),
        1,
        "exactly one deployment should remain dirty after partial push failure"
    );

    fixture.sync().await.expect("second sync should succeed");
    assert_eq!(
        fixture.http_client.call_count(Call::UpdateDeployment),
        3,
        "second sync should push only the previously-failed deployment (2 + 1 = 3 total)"
    );

    assert!(fixture.dirty_ids().await.is_empty(), "all should be clean");
}

fn fail_first_push(http_client: &MockClient) {
    let push_count = AtomicUsize::new(0);
    http_client.set_update_deployment(move || {
        let call_index = push_count.fetch_add(1, Ordering::SeqCst);
        if call_index == 0 {
            Err(app_err())
        } else {
            Ok(BackendDeployment::default())
        }
    });
}

#[tokio::test]
async fn dirty_flag_preserved_on_failure() {
    let fixture = Fixture::new("sync_push_dirty_preserved").await;
    let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
    fixture.http_client.set_update_deployment(|| Err(app_err()));

    fixture.sync().await.unwrap_err();
    let first_sync_calls = fixture.http_client.call_count(Call::UpdateDeployment);
    assert_eq!(
        first_sync_calls, 1,
        "first sync should attempt one deployment push"
    );

    assert_eq!(
        fixture.dirty_ids().await,
        ["dpl_1"],
        "deployment should still be dirty after push failure"
    );

    fixture
        .http_client
        .set_update_deployment(|| Ok(BackendDeployment::default()));
    fixture.sync().await.expect("second sync should succeed");
    assert_eq!(
        fixture.http_client.call_count(Call::UpdateDeployment),
        first_sync_calls + 1,
        "second sync should retry deployment push exactly once"
    );

    assert!(
        fixture.dirty_ids().await.is_empty(),
        "deployment should be clean after successful push"
    );
}
