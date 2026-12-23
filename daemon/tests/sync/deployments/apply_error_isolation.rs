// internal crates
use super::*;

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
