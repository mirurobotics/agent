// standard crates
use std::sync::Arc;
use std::time::Duration;

// internal crates
use crate::mocks::{calibration_sender::MockCalibrationSender, http_client::MockClient};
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

#[path = "sse_cursor.rs"]
mod cursor;
#[path = "sse_filter.rs"]
mod filter;

pub struct Fixture {
    state: Arc<State>,
    pub app: Router,
    pub shutdown_tx: broadcast::Sender<()>,
    _dir: test_dirs::TempDir,
}

impl Fixture {
    pub async fn new(name: &str) -> Self {
        Self::with_hub_opts(name, SpawnOptions::default()).await
    }

    pub async fn with_hub_opts(name: &str, opts: SpawnOptions) -> Self {
        let dir = test_dirs::temp(name).unwrap();
        let storage = Arc::new(create_storage(dir.dir()).await);
        let http_client = Arc::new(MockClient::default());
        let (token_mngr, _handle) = create_token_manager(dir.dir(), http_client.clone()).await;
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
            token_mngr: Arc::new(token_mngr),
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

    pub async fn request(&self, req: Request<Body>) -> (StatusCode, Vec<u8>) {
        let response = self.app.clone().oneshot(req).await.unwrap();
        let status = response.status();
        let bytes = body::to_bytes(response.into_body(), 65536).await.unwrap();
        (status, bytes.to_vec())
    }

    // SSE streams never end, so this reads frames until the timeout.
    pub async fn request_sse(&self, req: Request<Body>, timeout: Duration) -> (StatusCode, String) {
        let response = self.app.clone().oneshot(req).await.unwrap();
        let status = response.status();

        if !status.is_success() {
            let bytes = body::to_bytes(response.into_body(), 65536).await.unwrap();
            return (
                status,
                String::from_utf8(bytes.to_vec()).unwrap_or_default(),
            );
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

        (status, String::from_utf8(collected).unwrap_or_default())
    }

    pub fn event_hub(&self) -> &EventHub {
        &self.state.event_hub
    }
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
