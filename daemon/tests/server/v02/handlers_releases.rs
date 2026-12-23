// internal crates
use super::*;

#[tokio::test]
async fn get_release_returns_200() {
    let fixture = Fixture::new("handler_get_rls").await;
    let now = fixed_time();
    let rls = Release {
        id: "rls-1".into(),
        version: "1.0.0".into(),
        git_commit_id: Some("gc-1".into()),
        os: miru_daemon::models::Os::Linux,
        created_at: now,
        updated_at: now,
        file_rule_ids: Vec::new(),
    };
    fixture
        .state
        .storage
        .releases
        .write("rls-1".to_string(), rls, |_, _| false, Overwrite::Allow)
        .await
        .unwrap();

    let (status, bytes) = fixture.get("/v0.2/releases/rls-1").await;
    assert_eq!(status, StatusCode::OK);

    let actual: openapi::Release = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual.id, "rls-1");
    assert_eq!(actual.version, "1.0.0");
    assert_eq!(actual.git_commit_id, Some("gc-1".into()));
}

#[tokio::test]
async fn get_release_returns_404_when_missing() {
    let fixture = Fixture::new("handler_get_rls_404").await;

    let (status, bytes) = fixture.get("/v0.2/releases/nonexistent").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let actual: openapi::ErrorResponse = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual.error.code, "internal_server_error");
}

#[tokio::test]
async fn get_current_release_returns_200() {
    let fixture = Fixture::new("handler_get_cur_rls").await;
    let now = fixed_time();

    let dpl = Deployment {
        id: "dpl-1".into(),
        activity_status: DplActivity::Deployed,
        error_status: DplErrStatus::None,
        target_status: DplTarget::Deployed,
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

    let rls = Release {
        id: "rls-1".into(),
        version: "2.0.0".into(),
        git_commit_id: None,
        os: miru_daemon::models::Os::Linux,
        created_at: now,
        updated_at: now,
        file_rule_ids: vec!["fr-1".into(), "fr-2".into()],
    };
    fixture
        .state
        .storage
        .releases
        .write("rls-1".to_string(), rls, |_, _| false, Overwrite::Allow)
        .await
        .unwrap();

    let (status, bytes) = fixture.get("/v0.2/releases/current").await;
    assert_eq!(status, StatusCode::OK);

    let actual: openapi::Release = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual.id, "rls-1");
    assert_eq!(actual.version, "2.0.0");
    assert_eq!(actual.file_rule_ids, vec!["fr-1", "fr-2"]);
}

#[tokio::test]
async fn get_current_release_returns_404_when_no_deployed() {
    let fixture = Fixture::new("handler_get_cur_rls_404").await;

    let (status, _) = fixture.get("/v0.2/releases/current").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
