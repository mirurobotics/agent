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
