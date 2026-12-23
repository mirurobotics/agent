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

#[path = "."]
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

            let (status, bytes) = fixture.post("/v0.3/sync").await;
            assert_eq!(
                status,
                StatusCode::INTERNAL_SERVER_ERROR,
                "sync should fail, since the fixture drops the syncer's receiver"
            );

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
            assert_eq!(actual.status, openapi::DeviceStatus::DEVICE_STATUS_OFFLINE);
        }

        #[tokio::test]
        async fn get_device_returns_null_for_times_never_set() {
            let fixture = Fixture::new("handler_get_device_never_set").await;

            let (status, bytes) = fixture.get("/v0.3/device").await;
            assert_eq!(status, StatusCode::OK);

            let actual: openapi::Device = serde_json::from_slice(&bytes).unwrap();
            let times = (
                actual.last_synced_secs_ago,
                actual.last_connected_secs_ago,
                actual.last_disconnected_secs_ago,
            );
            assert_eq!(
                times,
                (None, None, None),
                "a time at the epoch was never set"
            );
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

    #[path = "handlers_deployments.rs"]
    mod deployments;

    #[path = "handlers_releases.rs"]
    mod releases;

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

    #[path = "."]
    #[path = "handlers_calibrations.rs"]
    mod calibrations;
}
