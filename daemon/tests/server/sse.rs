// standard crates
use std::sync::Arc;
use std::time::Duration;

// internal crates
use crate::mocks::{calibration_sender::MockCalibrationSender, http_client::MockClient};
use crate::server::reply::Reply;
use crate::test_utils::{
    calibrations::{cal_uploader, latest_store},
    filesys::dirs as test_dirs,
    sync::{create_storage, create_token_manager},
};
use miru_daemon::calibrations::{latest, UploaderOptions};
use miru_daemon::events::hub::{EventHub, SpawnOptions};
use miru_daemon::events::model::EventArgs;
use miru_daemon::models::{Deployment, DplActivity, DplTarget};
use miru_daemon::server::{routes, State};
use miru_daemon::sync::Syncer;

// external crates
use axum::body::{self, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

pub struct Fixture {
    state: Arc<State>,
    pub app: Router,
    pub shutdown_tx: broadcast::Sender<()>,
    _dir: test_dirs::TempDir,
}

pub struct SseReply {
    pub status: StatusCode,
    pub body: String,
}

impl Fixture {
    pub async fn new(name: &str) -> Self {
        Self::with_hub_opts(name, SpawnOptions::default()).await
    }

    pub async fn with_hub_opts(name: &str, opts: SpawnOptions) -> Self {
        let dir = test_dirs::temp(name).unwrap();
        let storage = Arc::new(create_storage(dir.dir()).await);
        let http_client = Arc::new(MockClient::default());
        let token_mngr_actor = create_token_manager(dir.dir(), http_client.clone()).await;
        let (sender, _receiver) = mpsc::channel(1);
        let syncer = Arc::new(Syncer::new(sender));

        let real_http_client =
            Arc::new(miru_daemon::http::Client::new("http://localhost:1").unwrap());

        let log_file = dir.file("events.jsonl");
        let (event_hub, _handle) = EventHub::spawn(log_file, opts).await.unwrap();

        let latest_cals = latest_store(&dir, latest::DEFAULT_CAPACITY).await;
        let cal_uploader = cal_uploader(
            &dir,
            MockCalibrationSender::new().0,
            UploaderOptions::default(),
            latest_cals.clone(),
        );

        let (shutdown_tx, _) = broadcast::channel::<()>(1);

        let state = Arc::new(State {
            storage,
            http_client: real_http_client,
            syncer,
            token_mngr: Arc::new(token_mngr_actor.handle),
            event_hub,
            cal_uploader: Arc::new(cal_uploader),
            latest_cals,
            shutdown_tx: shutdown_tx.clone(),
        });

        let app = routes::router(state.clone());

        Self {
            state,
            app,
            shutdown_tx,
            _dir: dir,
        }
    }

    pub async fn request(&self, req: Request<Body>) -> Reply {
        Reply::read(self.app.clone().oneshot(req).await.unwrap()).await
    }

    // SSE streams never end, so this reads frames until the timeout.
    pub async fn request_sse(&self, req: Request<Body>, timeout: Duration) -> SseReply {
        let response = self.app.clone().oneshot(req).await.unwrap();
        let status = response.status();

        if !status.is_success() {
            let bytes = body::to_bytes(response.into_body(), 65536).await.unwrap();
            return SseReply {
                status,
                body: String::from_utf8(bytes.to_vec()).unwrap_or_default(),
            };
        }

        let mut body = response.into_body();
        let mut collected = Vec::new();

        let _ = tokio::time::timeout(timeout, async {
            while let Some(Ok(frame)) = body.frame().await {
                if let Some(data) = frame.data_ref() {
                    collected.extend_from_slice(data);
                }
            }
        })
        .await;

        SseReply {
            status,
            body: String::from_utf8(collected).unwrap_or_default(),
        }
    }

    pub fn event_hub(&self) -> &EventHub {
        &self.state.event_hub
    }
}

#[tokio::test]
async fn malformed_last_event_id_returns_400() {
    let fixture = Fixture::new("sse_bad_lei").await;

    let req = Request::builder()
        .uri("/v0.3/events")
        .header("Last-Event-ID", "invalid")
        .body(Body::empty())
        .unwrap();

    let Reply { status, bytes, .. } = fixture.request(req).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let actual: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual["error"]["code"], "malformed_cursor");
}

#[tokio::test]
async fn after_param_takes_precedence_over_last_event_id() {
    let fixture = Fixture::new("sse_after_precedence").await;

    fixture.event_hub().publish(deployed()).await.unwrap();
    fixture.event_hub().publish(deployed()).await.unwrap();
    fixture.event_hub().publish(deployed()).await.unwrap();

    let req = Request::builder()
        .uri("/v0.3/events?after=2")
        .header("Last-Event-ID", "0")
        .header("Accept", "text/event-stream")
        .body(Body::empty())
        .unwrap();

    let SseReply { status, body } = fixture.request_sse(req, Duration::from_millis(200)).await;
    assert_eq!(status, StatusCode::OK);

    assert!(
        body.contains("id: 3"),
        "expected event 3 in response, body: {body}"
    );
    assert!(!body.contains("\nid: 1\n"), "should not contain event 1");
    assert!(!body.contains("\nid: 2\n"), "should not contain event 2");
}

#[tokio::test]
async fn non_utf8_last_event_id_returns_400() {
    let fixture = Fixture::new("sse_non_utf8").await;

    let req = Request::builder()
        .uri("/v0.3/events")
        .header("Last-Event-ID", &b"\xff\xfe"[..])
        .body(Body::empty())
        .unwrap();

    let Reply { status, bytes, .. } = fixture.request(req).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let actual: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual["error"]["code"], "malformed_cursor");
}

#[tokio::test]
async fn filters_events_by_type() {
    let fixture = Fixture::new("sse_filter").await;

    fixture.event_hub().publish(deployed()).await.unwrap();
    fixture.event_hub().publish(removed()).await.unwrap();
    fixture.event_hub().publish(deployed()).await.unwrap();

    let req = events_request("/v0.3/events?after=0&types=deployment.deployed");

    let SseReply { status, body } = fixture.request_sse(req, Duration::from_millis(200)).await;
    assert_eq!(status, StatusCode::OK);

    assert!(
        body.contains("event: deployment.deployed"),
        "expected deployed events, body: {body}"
    );
    assert!(
        !body.contains("event: deployment.removed"),
        "should not contain removed events, body: {body}"
    );
}

#[tokio::test]
async fn multiple_filter() {
    let fixture = Fixture::new("sse_multi_type").await;

    fixture.event_hub().publish(deployed()).await.unwrap();
    fixture.event_hub().publish(removed()).await.unwrap();

    let req = Request::builder()
        .uri("/v0.3/events?after=0&types=deployment.deployed,other.type")
        .header("Accept", "text/event-stream")
        .body(Body::empty())
        .unwrap();

    let SseReply { status, body } = fixture.request_sse(req, Duration::from_millis(200)).await;
    assert_eq!(status, StatusCode::OK);

    assert!(
        body.contains("event: deployment.deployed"),
        "expected deployed, body: {body}"
    );
    assert!(
        !body.contains("event: deployment.removed"),
        "should not contain removed events, body: {body}"
    );
}

#[tokio::test]
async fn empty_types_param_returns_all_events() {
    let fixture = Fixture::new("sse_empty_types").await;

    fixture.event_hub().publish(deployed()).await.unwrap();

    let req = events_request("/v0.3/events?after=0&types=");

    let SseReply { status, body } = fixture.request_sse(req, Duration::from_millis(200)).await;
    assert_eq!(status, StatusCode::OK);

    assert!(
        body.contains("event: deployment.deployed"),
        "empty types param should return all events, body: {body}"
    );
}

#[tokio::test]
async fn only_commas_types_param_returns_all_events() {
    let fixture = Fixture::new("sse_commas_types").await;

    fixture.event_hub().publish(deployed()).await.unwrap();

    let req = events_request("/v0.3/events?after=0&types=,,,");

    let SseReply { status, body } = fixture.request_sse(req, Duration::from_millis(200)).await;
    assert_eq!(status, StatusCode::OK);

    assert!(
        body.contains("event: deployment.deployed"),
        "types=,,, should return all events, body: {body}"
    );
}

#[tokio::test]
async fn types_with_whitespace_are_trimmed() {
    let fixture = Fixture::new("sse_types_ws").await;

    fixture.event_hub().publish(deployed()).await.unwrap();
    fixture.event_hub().publish(removed()).await.unwrap();

    let req = Request::builder()
        .uri("/v0.3/events?after=0&types=%20deployment.deployed%20,%20deployment.removed%20")
        .header("Accept", "text/event-stream")
        .body(Body::empty())
        .unwrap();

    let SseReply { status, body } = fixture.request_sse(req, Duration::from_millis(200)).await;
    assert_eq!(status, StatusCode::OK);

    assert!(
        body.contains("event: deployment.deployed"),
        "deployed should match after trim, body: {body}"
    );
    assert!(
        body.contains("event: deployment.removed"),
        "removed should match after trim, body: {body}"
    );
}

pub fn events_request(uri: &str) -> Request<Body> {
    Request::builder()
        .uri(uri)
        .header("Accept", "text/event-stream")
        .body(Body::empty())
        .unwrap()
}

pub fn deployed() -> EventArgs {
    EventArgs::deployed(&deployment()).unwrap()
}

pub fn removed() -> EventArgs {
    EventArgs::removed(&deployment()).unwrap()
}

fn deployment() -> Deployment {
    Deployment {
        id: "dpl-1".into(),
        release_id: "rls-1".into(),
        activity_status: DplActivity::Deployed,
        target_status: DplTarget::Deployed,
        ..Default::default()
    }
}
