// standard crates
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// internal crates
use crate::logs::CapturingWriter;
use crate::mocks::{calibration_sender::MockCalibrationSender, http_client::MockClient};
use crate::test_utils::{
    calibrations::{cal_uploader, latest_store},
    filesys::dirs as test_dirs,
    sync::{create_storage, create_token_manager},
};
use device_api_v02::models::ApiVersion;
use miru_daemon::calibrations::{latest, UploaderOptions};
use miru_daemon::events::hub::{EventHub, SpawnOptions};
use miru_daemon::server::{
    auth::BearerToken,
    routes,
    tcp::{self, BoundListener},
    ServerErr, State,
};
use miru_daemon::sync::Syncer;

// external crates
use axum::body::Body;
use axum::http::{header::AUTHORIZATION, Request, StatusCode};
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;
use tower::ServiceExt;

struct Fixture {
    state: Arc<State>,
    shutdown_tx: broadcast::Sender<()>,
    token: Arc<BearerToken>,
    _dir: test_dirs::TempDir,
}

struct RunningServer {
    addr: SocketAddr,
    handle: JoinHandle<Result<(), ServerErr>>,
}

impl Fixture {
    async fn new(name: &str) -> Self {
        let dir = test_dirs::temp(name).unwrap();
        let storage = Arc::new(create_storage(dir.dir()).await);
        let mock_client = Arc::new(MockClient::default());
        let token_mngr_actor = create_token_manager(dir.dir(), mock_client).await;
        let (sender, _receiver) = mpsc::channel(1);
        let syncer = Arc::new(Syncer::new(sender));
        let http_client = Arc::new(miru_daemon::http::Client::new("http://localhost:1").unwrap());
        let log_file = dir.file("events.jsonl");
        let (event_hub, _handle) = EventHub::spawn(log_file, SpawnOptions::default())
            .await
            .unwrap();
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
            http_client,
            syncer,
            token_mngr: Arc::new(token_mngr_actor.handle),
            event_hub,
            cal_uploader: Arc::new(cal_uploader),
            latest_cals,
            shutdown_tx: shutdown_tx.clone(),
        });
        Self {
            state,
            shutdown_tx,
            token: Arc::new(BearerToken::generate().unwrap()),
            _dir: dir,
        }
    }

    fn token(&self) -> &str {
        self.token.expose()
    }
}

fn no_proxy_client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

async fn start(fixture: &Fixture) -> RunningServer {
    let BoundListener { listener, port } = tcp::bind(0).await.unwrap();
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut shutdown_rx = fixture.shutdown_tx.subscribe();
    let handle = tcp::serve(
        listener,
        port,
        fixture.state.clone(),
        fixture.token.clone(),
        async move {
            let _ = shutdown_rx.recv().await;
        },
    );
    RunningServer { addr, handle }
}

async fn stop(fixture: &Fixture, handle: JoinHandle<Result<(), ServerErr>>) {
    let _ = fixture.shutdown_tx.send(());
    let joined = tokio::time::timeout(Duration::from_secs(10), handle)
        .await
        .expect("server did not shut down within 10s");
    joined.expect("server task panicked").unwrap();
}

fn health_url(addr: SocketAddr) -> String {
    format!("http://{addr}/{}/health", ApiVersion::API_VERSION)
}

pub mod bind {
    use super::*;

    #[tokio::test]
    async fn binds_ipv4_loopback_with_os_assigned_port() {
        let BoundListener { listener, port } = tcp::bind(0).await.unwrap();
        let addr = listener.local_addr().unwrap();
        assert_eq!(addr.ip(), Ipv4Addr::LOCALHOST);
        assert_eq!(addr.port(), port);
        assert_ne!(port, 0);
    }

    #[tokio::test]
    async fn binds_requested_port() {
        for _ in 0..8 {
            let BoundListener {
                listener: probe,
                port,
            } = tcp::bind(0).await.unwrap();
            drop(probe);

            let Ok(rebound) = tcp::bind(port).await else {
                continue;
            };
            assert_eq!(rebound.port, port);
            assert_eq!(rebound.listener.local_addr().unwrap().port(), port);
            return;
        }
        panic!("could not rebind a port this process just released");
    }

    #[tokio::test]
    async fn errors_when_port_in_use() {
        let taken = tcp::bind(0).await.unwrap();

        let err = tcp::bind(taken.port)
            .await
            .expect_err("port is already bound");
        assert!(matches!(err, ServerErr::BindTcpListenerErr(_)));
        assert!(err
            .to_string()
            .contains(&format!("127.0.0.1:{}", taken.port)));
    }
}

#[cfg(windows)]
pub mod windows_bind {
    // internal crates
    use super::*;

    // external crates
    use tokio::net::{TcpListener, TcpSocket, TcpStream};

    #[tokio::test]
    async fn rejects_second_bind_to_same_address() {
        let taken = tcp::bind(0).await.unwrap();
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, taken.port));

        let reuse = TcpSocket::new_v4().unwrap();
        reuse.set_reuseaddr(true).unwrap();
        assert!(
            reuse.bind(addr).is_err(),
            "SO_REUSEADDR bind to {addr} must fail"
        );

        let plain = TcpSocket::new_v4().unwrap();
        assert!(plain.bind(addr).is_err(), "plain bind to {addr} must fail");
    }

    #[tokio::test]
    async fn wildcard_bind_does_not_take_loopback_connections() {
        let BoundListener {
            listener: agent,
            port,
        } = tcp::bind(0).await.unwrap();
        let _wildcard = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))
            .await
            .expect("wildcard bind beside a specific bind must succeed");

        let _client = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(5), agent.accept())
            .await
            .expect("loopback connection must reach the agent, not the wildcard listener")
            .unwrap();
    }
}

#[path = "tcp_serve.rs"]
pub mod serve;

pub mod redaction {
    use super::*;

    #[tokio::test]
    async fn authorization_header_is_redacted_in_trace_spans() {
        let fixture = Fixture::new("tcp_authorization_header_is_redacted").await;
        let buf: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
        let subscriber = debug_subscriber(CapturingWriter(buf.clone()));
        let _guard = tracing::subscriber::set_default(subscriber);

        let request = Request::get(format!("/{}/health", ApiVersion::API_VERSION))
            .header(AUTHORIZATION, "Bearer not-a-real-secret")
            .header(AUTHORIZATION, "Bearer also-not-a-secret")
            .body(Body::empty())
            .unwrap();
        let response = routes::router(fixture.state.clone())
            .oneshot(request)
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let captured = String::from_utf8(buf.lock().unwrap().clone()).unwrap();
        assert!(
            captured.contains("Sensitive"),
            "trace output lacks a redacted header: {captured}"
        );
        assert!(
            !captured.contains("not-a-real-secret"),
            "trace output leaks the first credential: {captured}"
        );
        assert!(
            !captured.contains("also-not-a-secret"),
            "trace output leaks the second credential: {captured}"
        );
    }

    fn debug_subscriber(writer: CapturingWriter) -> impl tracing::Subscriber + Send + Sync {
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .with_ansi(false)
            .with_writer(writer)
            .finish()
    }
}
