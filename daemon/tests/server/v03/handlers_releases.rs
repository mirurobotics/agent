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

    let Reply { status, bytes, .. } = fixture.get("/v0.3/releases/rls-1").await;
    assert_eq!(status, StatusCode::OK);

    let actual: openapi::Release = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual.id, "rls-1");
    assert_eq!(actual.version, "1.0.0");
    assert_eq!(actual.git_commit_id, Some("gc-1".into()));
}

#[tokio::test]
async fn get_release_returns_404_when_missing() {
    let fixture = Fixture::new("handler_get_rls_404").await;

    let Reply { status, bytes, .. } = fixture.get("/v0.3/releases/nonexistent").await;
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

    let Reply { status, bytes, .. } = fixture.get("/v0.3/releases/current").await;
    assert_eq!(status, StatusCode::OK);

    let actual: openapi::Release = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual.id, "rls-1");
    assert_eq!(actual.version, "2.0.0");
    assert_eq!(actual.file_rule_ids, vec!["fr-1", "fr-2"]);
}

#[tokio::test]
async fn get_current_release_returns_404_when_no_deployed() {
    let fixture = Fixture::new("handler_get_cur_rls_404").await;

    let Reply { status, .. } = fixture.get("/v0.3/releases/current").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

mod git_commits {
    use super::*;

    #[tokio::test]
    async fn get_git_commit_returns_200() {
        let fixture = Fixture::new("handler_get_gc").await;
        let now = fixed_time();
        let git_commit = GitCommit {
            id: "gc-1".into(),
            sha: "abc123".into(),
            message: "initial commit".into(),
            repository_owner: "owner".into(),
            repository_name: "repo".into(),
            repository_type: "github".into(),
            repository_url: "https://github.com/owner/repo".into(),
            commit_url: "https://github.com/owner/repo/commit/abc123".into(),
            created_at: now,
        };
        fixture
            .state
            .storage
            .git_commits
            .write(
                "gc-1".to_string(),
                git_commit,
                |_, _| false,
                Overwrite::Allow,
            )
            .await
            .unwrap();

        let Reply { status, bytes, .. } = fixture.get("/v0.3/git_commits/gc-1").await;
        assert_eq!(status, StatusCode::OK);

        let actual: openapi::GitCommit = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(actual.id, "gc-1");
        assert_eq!(actual.sha, "abc123");
        assert_eq!(actual.message, "initial commit");
    }

    #[tokio::test]
    async fn get_git_commit_returns_404_when_missing() {
        let fixture = Fixture::new("handler_get_gc_404").await;

        let Reply { status, bytes, .. } = fixture.get("/v0.3/git_commits/nonexistent").await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let actual: openapi::ErrorResponse = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(actual.error.code, "internal_server_error");
    }
}

mod file_rules {
    use super::*;

    #[tokio::test]
    async fn get_file_rule_returns_200() {
        let fixture = Fixture::new("handler_get_fr").await;
        let rule = upload_rule("fr-1");
        store_rule(&fixture, rule.clone()).await;

        let Reply { status, bytes, .. } = fixture.get("/v0.3/file_rules/fr-1").await;
        assert_eq!(status, StatusCode::OK);

        let actual: openapi::BaseFileRule = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(actual, openapi::BaseFileRule::from(&rule));
    }

    #[tokio::test]
    async fn get_file_rule_returns_404_when_missing() {
        let fixture = Fixture::new("handler_get_fr_404").await;

        let Reply { status, bytes, .. } = fixture.get("/v0.3/file_rules/nonexistent").await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let actual: openapi::ErrorResponse = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(actual.error.code, "internal_server_error");
    }

    fn upload_rule(id: &str) -> FileRule {
        FileRule {
            id: id.into(),
            name: "logs".into(),
            upload: Some(FileRuleUpload {
                upload_collection_id: "uc-1".into(),
                upload_collection_name: "logs".into(),
                bucket_id: "bkt-1".into(),
                bucket_name: "fleet-logs".into(),
                path: "robots/".into(),
                timezone: UploadTimezone::Device,
                bundle: None,
            }),
            retention: Some(FileRuleRetention {
                require_upload: Some(true),
                ttl_secs: 3600,
            }),
            created_at: fixed_time(),
            updated_at: fixed_time(),
            ..Default::default()
        }
    }

    async fn store_rule(fixture: &Fixture, rule: FileRule) {
        fixture
            .state
            .storage
            .file_rules
            .write_if_absent(rule.id.clone(), rule, |_, _| false)
            .await
            .unwrap();
    }
}
