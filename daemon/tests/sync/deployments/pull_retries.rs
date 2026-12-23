// internal crates
use super::*;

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
