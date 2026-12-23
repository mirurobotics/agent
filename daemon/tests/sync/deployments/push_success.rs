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
