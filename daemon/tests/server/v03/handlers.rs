// internal crates
use device_api_v03::models::{
    ApiGitCommit, ApiVersion, HealthResponse, ReleaseVersion, VersionResponse,
};
use miru_daemon::server::v03::handlers;
use miru_daemon::version::{self, COMMIT, VERSION};

// external crates
use axum::body;
use axum::http::StatusCode;
use axum::response::IntoResponse;

pub mod health {
    use super::*;

    #[tokio::test]
    async fn returns_ok_with_status() {
        let response = handlers::health().await.into_response();
        assert_eq!(response.status(), StatusCode::OK);

        let bytes = body::to_bytes(response.into_body(), 1024).await.unwrap();
        let actual: HealthResponse = serde_json::from_slice(&bytes).unwrap();
        let expected = HealthResponse {
            status: "ok".to_string(),
        };
        assert_eq!(actual, expected);
    }
}

pub mod version_tests {
    use super::*;

    #[tokio::test]
    async fn returns_ok_with_version_and_commit() {
        let response = handlers::version().await.into_response();
        assert_eq!(response.status(), StatusCode::OK);

        let bytes = body::to_bytes(response.into_body(), 4096).await.unwrap();
        let actual: VersionResponse = serde_json::from_slice(&bytes).unwrap();
        let expected = VersionResponse {
            version: VERSION.to_string(),
            git_commit: COMMIT.to_string(),
            api_version: ApiVersion::API_VERSION.to_string(),
            api_git_commit: ApiGitCommit::API_GIT_COMMIT.to_string(),
            api_release_version: ReleaseVersion::RELEASE_VERSION.to_string(),
            rust_version: version::RUST_VERSION.to_string(),
            build_date: version::BUILD_DATE.to_string(),
            os: version::OS.to_string(),
            arch: version::ARCH.to_string(),
        };
        assert_eq!(actual, expected);
    }

    #[tokio::test]
    async fn api_release_version_extends_api_version() {
        let response = handlers::version().await.into_response();

        let bytes = body::to_bytes(response.into_body(), 4096).await.unwrap();
        let actual: VersionResponse = serde_json::from_slice(&bytes).unwrap();
        let prefix = format!("{}.", actual.api_version);
        assert!(actual.api_release_version.starts_with(&prefix));
    }
}

pub mod routes {
    use std::sync::Arc;

    use axum::body::{self, Body};
    use axum::http::{header, HeaderMap, Request, StatusCode};
    use axum::routing::get;
    use axum::Router;
    use tower::ServiceExt;

    use device_api_v03::models as openapi;
    use miru_daemon::calibrations::{latest, UploaderOptions};
    use miru_daemon::events::hub::{EventHub, SpawnOptions};
    use miru_daemon::filesys::Overwrite;
    use miru_daemon::models::{
        Deployment, Device, DplActivity, DplErrStatus, DplTarget, FileRule, FileRuleRetention,
        FileRuleUpload, GitCommit, Release, UploadTimezone,
    };
    use miru_daemon::server::{routes, State};
    use miru_daemon::sync::Syncer;

    use crate::mocks::calibration_sender::MockCalibrationSender;
    use crate::mocks::http_client::{self as mock, MockClient};
    use crate::test_utils::calibrations::{cal_uploader, latest_store};
    use crate::test_utils::filesys::dirs as test_dirs;
    use crate::test_utils::sync::{create_storage, create_token_manager};

    use chrono::{DateTime, TimeZone, Utc};
    use serde_json::json;
    use tokio::sync::{broadcast, mpsc};

    fn fixed_time() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2025, 6, 15, 12, 0, 0).unwrap()
    }

    struct Fixture {
        state: Arc<State>,
        app: Router,
        _dir: test_dirs::TempDir,
        _backend: mock::Server,
    }

    impl Fixture {
        async fn new(name: &str) -> Self {
            let options = UploaderOptions::default();
            Self::with_calibration_options(name, options, latest::DEFAULT_CAPACITY).await
        }

        async fn with_calibration_options(
            name: &str,
            options: UploaderOptions,
            latest_capacity: usize,
        ) -> Self {
            let dir = test_dirs::temp(name).unwrap();
            let storage = Arc::new(create_storage(dir.dir()).await);
            let http_client = Arc::new(MockClient::default());
            let (token_mngr, _handle) = create_token_manager(dir.dir(), http_client.clone()).await;
            let (sender, _receiver) = mpsc::channel(1);
            let syncer = Arc::new(Syncer::new(sender));

            // Backend mock server. Handlers that reach the cache-miss fallback
            // hit this server; all routes respond with 404 so the raw
            // RequestFailed error propagates through (HTTP 404 to clients).
            let backend_router = Router::new()
                .route("/deployments/{id}", get(mock::not_found))
                .route("/releases/{id}", get(mock::not_found))
                .route("/git_commits/{id}", get(mock::not_found))
                .route("/file_rules/{id}", get(mock::not_found));
            let backend = mock::run_server(backend_router).await;
            let real_http_client =
                Arc::new(miru_daemon::http::Client::new(&backend.base_url).unwrap());

            let log_file = dir.file("events.jsonl");
            let (event_hub, _hub_handle) = EventHub::spawn(log_file, SpawnOptions::default())
                .await
                .unwrap();

            let latest_cals = latest_store(&dir, latest_capacity).await;
            let cal_uploader = cal_uploader(
                &dir,
                MockCalibrationSender::new().0,
                options,
                latest_cals.clone(),
            );

            let (shutdown_tx, _) = broadcast::channel::<()>(1);
            let state = Arc::new(State {
                storage,
                http_client: real_http_client,
                syncer,
                token_mngr: Arc::new(token_mngr),
                event_hub,
                cal_uploader: Arc::new(cal_uploader),
                latest_cals,
                shutdown_tx,
            });

            let app = routes::router(state.clone());

            Self {
                state,
                app,
                _dir: dir,
                _backend: backend,
            }
        }

        async fn get(&self, uri: &str) -> (StatusCode, Vec<u8>) {
            let (status, _, bytes) = self.get_with_headers(uri).await;
            (status, bytes)
        }

        async fn get_with_headers(&self, uri: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
            let response = self
                .app
                .clone()
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            let status = response.status();
            let headers = response.headers().clone();
            let bytes = body::to_bytes(response.into_body(), 16384).await.unwrap();
            (status, headers, bytes.to_vec())
        }

        async fn post(&self, uri: &str) -> (StatusCode, Vec<u8>) {
            let response = self
                .app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(uri)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            let status = response.status();
            let bytes = body::to_bytes(response.into_body(), 16384).await.unwrap();
            (status, bytes.to_vec())
        }

        async fn post_json(&self, uri: &str, body: String) -> (StatusCode, Vec<u8>) {
            let response = self
                .app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(uri)
                        .header("content-type", "application/json")
                        .body(Body::from(body))
                        .unwrap(),
                )
                .await
                .unwrap();
            let status = response.status();
            let bytes = body::to_bytes(response.into_body(), 16384).await.unwrap();
            (status, bytes.to_vec())
        }
    }

    mod sync {
        use super::*;

        #[tokio::test]
        async fn sync_returns_500_when_syncer_channel_closed() {
            let fixture = Fixture::new("handler_sync").await;

            // The syncer's receiver is dropped in the fixture, so sync will fail
            let (status, bytes) = fixture.post("/v0.3/sync").await;
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);

            let actual: openapi::ErrorResponse = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(actual.error.code, "internal_server_error");
        }

        #[tokio::test]
        async fn device_sync_returns_404() {
            let fixture = Fixture::new("handler_device_sync_removed").await;

            let (status, _) = fixture.post("/v0.3/device/sync").await;
            assert_eq!(status, StatusCode::NOT_FOUND);
        }
    }

    mod device {
        use super::*;

        #[tokio::test]
        async fn get_device_returns_200() {
            let fixture = Fixture::new("handler_get_device").await;

            let (status, bytes) = fixture.get("/v0.3/device").await;
            assert_eq!(status, StatusCode::OK);

            let actual: openapi::Device = serde_json::from_slice(&bytes).unwrap();
            // default device has empty id and offline status
            assert_eq!(actual.status, openapi::DeviceStatus::DEVICE_STATUS_OFFLINE);
        }

        #[tokio::test]
        async fn get_device_returns_null_for_times_never_set() {
            let fixture = Fixture::new("handler_get_device_never_set").await;

            let (status, bytes) = fixture.get("/v0.3/device").await;
            assert_eq!(status, StatusCode::OK);

            // the default device's times are the epoch, so never set
            let actual: openapi::Device = serde_json::from_slice(&bytes).unwrap();
            let times = (
                actual.last_synced_secs_ago,
                actual.last_connected_secs_ago,
                actual.last_disconnected_secs_ago,
            );
            assert_eq!(times, (None, None, None));
        }

        #[tokio::test]
        async fn get_device_returns_secs_ago_for_times_set() {
            let fixture = Fixture::new("handler_get_device_times_set").await;
            let device = Device {
                last_connected_at: Utc::now(),
                ..Device::default()
            };
            fixture.state.storage.device.write(device).await.unwrap();

            let (status, bytes) = fixture.get("/v0.3/device").await;
            assert_eq!(status, StatusCode::OK);

            let actual: openapi::Device = serde_json::from_slice(&bytes).unwrap();
            assert!(actual.last_connected_secs_ago.is_some());
        }
    }

    mod deployments {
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

            let (status, bytes) = fixture.get("/v0.3/deployments/dpl-1").await;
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

            let (status, bytes) = fixture.get("/v0.3/deployments/nonexistent").await;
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

            let (status, bytes) = fixture.get("/v0.3/deployments/current").await;
            assert_eq!(status, StatusCode::OK);

            let actual: openapi::Deployment = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(actual.id, "dpl-cur");
        }

        #[tokio::test]
        async fn get_current_deployment_returns_404_when_queued() {
            let fixture = Fixture::new("handler_get_cur_dpl_404").await;

            // Store a queued deployment (not deployed)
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

            let (status, _bytes) = fixture.get("/v0.3/deployments/current").await;
            assert_eq!(status, StatusCode::NOT_FOUND);
        }

        #[tokio::test]
        async fn current_route_not_captured_as_deployment_id() {
            let fixture = Fixture::new("handler_cur_route").await;
            let now = fixed_time();

            // Store a deployment whose ID is literally "current"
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

            // GET /deployments/current should resolve via find_one("deployed")
            // and return 404 (no deployed deployment), NOT the deployment named "current"
            let (status, _) = fixture.get("/v0.3/deployments/current").await;
            assert_eq!(status, StatusCode::NOT_FOUND);
        }
    }

    mod releases {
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

            let (status, bytes) = fixture.get("/v0.3/releases/rls-1").await;
            assert_eq!(status, StatusCode::OK);

            let actual: openapi::Release = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(actual.id, "rls-1");
            assert_eq!(actual.version, "1.0.0");
            assert_eq!(actual.git_commit_id, Some("gc-1".into()));
        }

        #[tokio::test]
        async fn get_release_returns_404_when_missing() {
            let fixture = Fixture::new("handler_get_rls_404").await;

            let (status, bytes) = fixture.get("/v0.3/releases/nonexistent").await;
            assert_eq!(status, StatusCode::NOT_FOUND);

            let actual: openapi::ErrorResponse = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(actual.error.code, "internal_server_error");
        }

        #[tokio::test]
        async fn get_current_release_returns_200() {
            let fixture = Fixture::new("handler_get_cur_rls").await;
            let now = fixed_time();

            // Store a deployed deployment referencing rls-1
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

            // Store the release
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

            let (status, bytes) = fixture.get("/v0.3/releases/current").await;
            assert_eq!(status, StatusCode::OK);

            let actual: openapi::Release = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(actual.id, "rls-1");
            assert_eq!(actual.version, "2.0.0");
            assert_eq!(actual.file_rule_ids, vec!["fr-1", "fr-2"]);
        }

        #[tokio::test]
        async fn get_current_release_returns_404_when_no_deployed() {
            let fixture = Fixture::new("handler_get_cur_rls_404").await;

            let (status, _) = fixture.get("/v0.3/releases/current").await;
            assert_eq!(status, StatusCode::NOT_FOUND);
        }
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

            let (status, bytes) = fixture.get("/v0.3/git_commits/gc-1").await;
            assert_eq!(status, StatusCode::OK);

            let actual: openapi::GitCommit = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(actual.id, "gc-1");
            assert_eq!(actual.sha, "abc123");
            assert_eq!(actual.message, "initial commit");
        }

        #[tokio::test]
        async fn get_git_commit_returns_404_when_missing() {
            let fixture = Fixture::new("handler_get_gc_404").await;

            let (status, bytes) = fixture.get("/v0.3/git_commits/nonexistent").await;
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

            let (status, bytes) = fixture.get("/v0.3/file_rules/fr-1").await;
            assert_eq!(status, StatusCode::OK);

            let actual: openapi::BaseFileRule = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(actual, openapi::BaseFileRule::from(&rule));
        }

        #[tokio::test]
        async fn get_file_rule_returns_404_when_missing() {
            let fixture = Fixture::new("handler_get_fr_404").await;

            let (status, bytes) = fixture.get("/v0.3/file_rules/nonexistent").await;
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

    mod calibrations {
        use super::*;

        const URI: &str = "/v0.3/calibrations";
        const INVALIDATE_URI: &str = "/v0.3/calibrations/latest/invalidate";

        #[tokio::test]
        async fn create_returns_200_with_report_id_and_reported_at() {
            let fixture = Fixture::new("handler_create_calibration").await;

            let (status, bytes) = fixture.post_json(URI, request("yaml", "offset: 1\n")).await;
            assert_eq!(status, StatusCode::OK);

            let actual: openapi::CreateCalibrationResponse =
                serde_json::from_slice(&bytes).unwrap();
            assert!(!actual.report_id.is_nil());
            assert!(DateTime::parse_from_rfc3339(&actual.reported_at).is_ok());
        }

        #[tokio::test]
        async fn create_accepts_1_mib_of_content_escaping_doubles() {
            let fixture = Fixture::new("handler_create_calibration_1mib").await;
            let data = "\n".repeat(1024 * 1024);

            let (status, _) = fixture.post_json(URI, request("text", &data)).await;
            assert_eq!(status, StatusCode::OK);
        }

        #[tokio::test]
        async fn create_returns_413_when_content_is_over_1_mib() {
            let fixture = Fixture::new("handler_create_calibration_too_large").await;
            let data = "x".repeat(1024 * 1024 + 1);

            let (status, bytes) = fixture.post_json(URI, request("text", &data)).await;
            assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
            assert_eq!(error_code(&bytes), "calibration_too_large");
        }

        #[tokio::test]
        async fn create_returns_413_when_body_is_over_the_limit() {
            let fixture = Fixture::new("handler_create_calibration_body_too_large").await;
            let data = "x".repeat(routes::MAX_REQUEST_BYTES);

            let (status, bytes) = fixture.post_json(URI, request("text", &data)).await;
            assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
            assert_eq!(error_code(&bytes), "calibration_too_large");
        }

        #[tokio::test]
        async fn create_returns_422_for_malformed_json() {
            let fixture = Fixture::new("handler_create_calibration_malformed").await;

            let (status, bytes) = fixture.post_json(URI, "{".to_string()).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(error_code(&bytes), "invalid_request");
        }

        #[tokio::test]
        async fn create_returns_422_for_a_missing_required_field() {
            let fixture = Fixture::new("handler_create_calibration_missing_field").await;
            let body = json!({ "content": { "format": "json", "data": "{}" } }).to_string();

            let (status, bytes) = fixture.post_json(URI, body).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(error_code(&bytes), "invalid_request");
        }

        #[tokio::test]
        async fn create_returns_422_for_an_unknown_format() {
            let fixture = Fixture::new("handler_create_calibration_unknown_format").await;

            let (status, bytes) = fixture.post_json(URI, request("toml", "a = 1")).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(error_code(&bytes), "invalid_request");
        }

        #[tokio::test]
        async fn create_returns_422_for_a_role_or_aspect() {
            let fixture = Fixture::new("handler_create_calibration_role_or_aspect").await;

            for field in ["role", "aspect"] {
                let mut body = json!({
                    "component": "arm",
                    "content": { "format": "json", "data": "{}" },
                });
                body[field] = json!("left");

                let (status, bytes) = fixture.post_json(URI, body.to_string()).await;
                assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{field}");
                assert_eq!(error_code(&bytes), "invalid_request", "{field}");
            }
        }

        #[tokio::test]
        async fn create_returns_507_when_the_buffer_is_full() {
            let options = UploaderOptions {
                capacity: 0,
                ..UploaderOptions::default()
            };
            let name = "handler_calibration_full";
            let capacity = latest::DEFAULT_CAPACITY;
            let fixture = Fixture::with_calibration_options(name, options, capacity).await;

            let (status, bytes) = fixture.post_json(URI, request("json", "{}")).await;
            assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
            assert_eq!(error_code(&bytes), "calibration_buffer_full");
        }

        #[tokio::test]
        async fn create_returns_507_when_the_store_is_full() {
            let options = UploaderOptions::default();
            let fixture = Fixture::with_calibration_options("handler_store_full", options, 0).await;

            let (status, bytes) = fixture.post_json(URI, request("json", "{}")).await;
            assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
            assert_eq!(error_code(&bytes), "calibration_store_full");
        }

        #[tokio::test]
        async fn list_latest_returns_200_with_matching_calibrations() {
            let fixture = Fixture::new("handler_list_latest_calibrations").await;
            let created = report(&fixture).await;
            let leg = json!({
                "component": "leg",
                "content": { "format": "yaml", "data": "offset: 2\n" },
            });
            let (status, _) = fixture.post_json(URI, leg.to_string()).await;
            assert_eq!(status, StatusCode::OK);

            let uri = "/v0.3/calibrations/latest?component=arm-left,hand";
            let (status, bytes) = fixture.get(uri).await;
            assert_eq!(status, StatusCode::OK);

            let actual: openapi::LatestCalibrationsResponse =
                serde_json::from_slice(&bytes).unwrap();
            let ids: Vec<_> = actual
                .calibrations
                .iter()
                .map(|calibration| calibration.report_id)
                .collect();
            assert_eq!(ids, [created.report_id]);
        }

        #[tokio::test]
        async fn list_latest_returns_200_with_invalidated_at() {
            let fixture = Fixture::new("handler_list_latest_calibrations_invalidated").await;
            let created = report(&fixture).await;
            let invalidated_at = fixed_time();
            fixture
                .state
                .latest_cals
                .invalidate(created.report_id, invalidated_at)
                .await
                .unwrap();

            let (status, bytes) = fixture.get("/v0.3/calibrations/latest").await;
            assert_eq!(status, StatusCode::OK);

            let actual: openapi::LatestCalibrationsResponse =
                serde_json::from_slice(&bytes).unwrap();
            assert_eq!(actual.calibrations.len(), 1);
            assert_eq!(
                actual.calibrations[0].invalidated_at,
                Some(invalidated_at.to_rfc3339())
            );
        }

        #[tokio::test]
        async fn list_latest_returns_422_for_a_repeated_filter() {
            let fixture = Fixture::new("handler_list_latest_calibrations_repeated").await;

            let uri = "/v0.3/calibrations/latest?component=a&component=b";
            let (status, bytes) = fixture.get(uri).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(error_code(&bytes), "invalid_request");
        }

        #[tokio::test]
        async fn list_latest_returns_422_for_a_role_or_aspect() {
            let fixture = Fixture::new("handler_list_latest_calibrations_role_or_aspect").await;

            for field in ["role", "aspect"] {
                let uri = format!("/v0.3/calibrations/latest?component=arm&{field}=left");
                let (status, bytes) = fixture.get(&uri).await;
                assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{field}");
                assert_eq!(error_code(&bytes), "invalid_request", "{field}");
            }
        }

        #[tokio::test]
        async fn invalidate_latest_returns_200_with_the_calibration() {
            let fixture = Fixture::new("handler_invalidate_latest_calibration").await;
            let created = report(&fixture).await;
            let body = json!({
                "component": "arm-left",
                "report_id": created.report_id,
                "reason": "power cycle",
            });

            let before = Utc::now();
            let (status, bytes) = fixture.post_json(INVALIDATE_URI, body.to_string()).await;
            let after = Utc::now();
            assert_eq!(status, StatusCode::OK);

            let actual: openapi::Calibration = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(actual.report_id, created.report_id);
            let invalidated_at = actual.invalidated_at.unwrap();
            let invalidated_at = DateTime::parse_from_rfc3339(&invalidated_at).unwrap();
            assert!(
                (before..=after).contains(&invalidated_at),
                "{invalidated_at}"
            );
        }

        #[tokio::test]
        async fn invalidate_latest_returns_404_when_nothing_matches() {
            let fixture = Fixture::new("handler_invalidate_latest_calibration_404").await;
            report(&fixture).await;
            let unknown_component = json!({ "component": "leg", "reason": "power cycle" });
            let other_report = json!({
                "component": "arm-left",
                "report_id": "00000000-0000-0000-0000-000000000000",
                "reason": "power cycle",
            });

            for body in [unknown_component, other_report] {
                let (status, bytes) = fixture.post_json(INVALIDATE_URI, body.to_string()).await;
                assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
                assert_eq!(error_code(&bytes), "resource_not_found", "{body}");
            }
        }

        #[tokio::test]
        async fn invalidate_latest_returns_422_without_a_reason() {
            let fixture = Fixture::new("handler_invalidate_latest_calibration_422").await;
            report(&fixture).await;
            let blank = json!({ "component": "arm-left", "reason": " " });
            let missing = json!({ "component": "arm-left" });

            for body in [blank, missing] {
                let (status, bytes) = fixture.post_json(INVALIDATE_URI, body.to_string()).await;
                assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
                assert_eq!(error_code(&bytes), "invalid_request", "{body}");
            }
        }

        #[tokio::test]
        async fn get_content_returns_200_with_the_bytes_and_headers() {
            let fixture = Fixture::new("handler_get_latest_calibration_content").await;
            let created = report(&fixture).await;
            let uri = format!("{URI}/latest/{}/content", created.report_id);

            let (status, headers, bytes) = fixture.get_with_headers(&uri).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(headers[header::CONTENT_TYPE], "application/yaml");
            let disposition = format!("inline; filename=\"{}.yaml\"", created.report_id);
            assert_eq!(headers[header::CONTENT_DISPOSITION], disposition);
            assert_eq!(bytes, b"offset: 1\n");
        }

        #[tokio::test]
        async fn get_content_returns_404_for_a_non_uuid_report_id() {
            let fixture = Fixture::new("handler_get_latest_calibration_content_404").await;

            let uri = "/v0.3/calibrations/latest/not-a-report/content";
            let (status, bytes) = fixture.get(uri).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(error_code(&bytes), "resource_not_found");
        }

        fn error_code(bytes: &[u8]) -> String {
            let actual: openapi::ErrorResponse = serde_json::from_slice(bytes).unwrap();
            actual.error.code
        }

        async fn report(fixture: &Fixture) -> openapi::CreateCalibrationResponse {
            let (status, bytes) = fixture.post_json(URI, request("yaml", "offset: 1\n")).await;
            assert_eq!(status, StatusCode::OK);
            serde_json::from_slice(&bytes).unwrap()
        }

        fn request(format: &str, data: &str) -> String {
            json!({
                "component": "arm-left",
                "serial_number": "SN-1",
                "reported_by": "Ada Lovelace",
                "content": { "format": format, "data": data },
            })
            .to_string()
        }
    }
}
