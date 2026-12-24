// internal crates
use super::*;

#[tokio::test]
async fn get_deployment_returns_200() {
    let fixture = Fixture::new("handler_get_dpl").await;
    let now = fixed_time();
    let dpl = Deployment {
        id: "dpl-1".into(),
        description: "test deploy".into(),
        activity_status: DplActivity::Deployed,
        error_status: DplErrStatus::None,
        target_status: DplTarget::Deployed,
        device_id: "dev-1".into(),
        release_id: "rls-1".into(),
        created_at: now,
        updated_at: now,
        ..Default::default()
    };
    fixture
        .state
        .storage
        .deployments
        .write("dpl-1".to_string(), dpl, |_, _| false, Overwrite::Allow)
        .await
        .unwrap();

    let Reply { status, bytes, .. } = fixture.get("/v0.2/deployments/dpl-1").await;
    assert_eq!(status, StatusCode::OK);

    let actual: openapi::Deployment = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual.id, "dpl-1");
    assert_eq!(
        actual.activity_status,
        openapi::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_DEPLOYED
    );
}

#[tokio::test]
async fn get_deployment_returns_404_when_missing() {
    let fixture = Fixture::new("handler_get_dpl_404").await;

    let Reply { status, bytes, .. } = fixture.get("/v0.2/deployments/nonexistent").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let actual: openapi::ErrorResponse = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual.error.code, "internal_server_error");
}

#[tokio::test]
async fn get_current_deployment_returns_200() {
    let fixture = Fixture::new("handler_get_cur_dpl").await;
    let now = fixed_time();
    let dpl = Deployment {
        id: "dpl-cur".into(),
        description: "current".into(),
        activity_status: DplActivity::Deployed,
        error_status: DplErrStatus::None,
        target_status: DplTarget::Deployed,
        device_id: "dev-1".into(),
        release_id: "rls-1".into(),
        created_at: now,
        updated_at: now,
        ..Default::default()
    };
    fixture
        .state
        .storage
        .deployments
        .write("dpl-cur".to_string(), dpl, |_, _| false, Overwrite::Allow)
        .await
        .unwrap();

    let Reply { status, bytes, .. } = fixture.get("/v0.2/deployments/current").await;
    assert_eq!(status, StatusCode::OK);

    let actual: openapi::Deployment = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual.id, "dpl-cur");
}

#[tokio::test]
async fn get_current_deployment_returns_404_when_queued() {
    let fixture = Fixture::new("handler_get_cur_dpl_404").await;

    let dpl = Deployment {
        id: "dpl-queued".into(),
        activity_status: DplActivity::Queued,
        ..Default::default()
    };
    fixture
        .state
        .storage
        .deployments
        .write(
            "dpl-queued".to_string(),
            dpl,
            |_, _| false,
            Overwrite::Allow,
        )
        .await
        .unwrap();

    let Reply { status, .. } = fixture.get("/v0.2/deployments/current").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn current_route_not_captured_as_deployment_id() {
    let fixture = Fixture::new("handler_cur_route").await;
    let now = fixed_time();

    let dpl = Deployment {
        id: "current".into(),
        description: "named current".into(),
        activity_status: DplActivity::Queued,
        error_status: DplErrStatus::None,
        target_status: DplTarget::Staged,
        device_id: "dev-1".into(),
        release_id: "rls-1".into(),
        created_at: now,
        updated_at: now,
        ..Default::default()
    };
    fixture
        .state
        .storage
        .deployments
        .write("current".to_string(), dpl, |_, _| false, Overwrite::Allow)
        .await
        .unwrap();

    let Reply { status, .. } = fixture.get("/v0.2/deployments/current").await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "`current` should mean the deployed deployment, not one with that ID"
    );
}
