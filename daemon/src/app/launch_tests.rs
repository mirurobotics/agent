// internal crates
use crate::app::launch::*;
use crate::disk::{Layout, Settings};
use crate::filesys::WriteOptions;
use crate::network::MqttHost;
use crate::test_utils::{filesys::files as test_files, layout::TempLayout};

#[tokio::test]
async fn prepare_device_completes_on_shutdown() {
    let latch = Latch::new();
    latch.trigger();
    let cases = [
        ("before activation", TempLayout::empty("launch")),
        ("before upgrade", activated_layout().await),
    ];
    for (name, test) in cases {
        let result = prepare_device(&test.layout, &latch).await;
        assert_eq!(ControlFlow::Break(RunOutcome::Completed), result, "{name}");
    }
}

#[tokio::test]
async fn prepare_device_fails_on_missing_settings() {
    let test = up_to_date_layout().await;

    let result = prepare_device(&test.layout, &Latch::new()).await;

    assert_eq!(ControlFlow::Break(RunOutcome::Failed), result);
}

#[tokio::test]
async fn prepare_device_returns_them_once_up_to_date() {
    let test = up_to_date_layout().await;
    write_settings(&test.layout, &custom_settings()).await;

    let result = prepare_device(&test.layout, &Latch::new()).await;

    assert_eq!(ControlFlow::Continue(custom_settings()), result);
}

#[tokio::test]
async fn reconcile_agent_version_fails_without_keys() {
    let test = TempLayout::empty("launch");

    let result = reconcile_agent_version(&test.layout, &Latch::new()).await;

    assert_eq!(ControlFlow::Break(RunOutcome::Failed), result);
}

#[tokio::test]
async fn bootstrap_host_falls_back_to_default() {
    let test = TempLayout::empty("launch");
    let host = get_bootstrap_backend_host(&test.layout).await;
    assert_eq!(BackendHost::default(), host);

    write_settings(&test.layout, &custom_settings()).await;
    let host = get_bootstrap_backend_host(&test.layout).await;
    assert_eq!(custom_settings().backend.host, host);
}

#[test]
fn build_app_options_maps_every_setting() {
    let test = TempLayout::empty("launch");
    let broker = MqttHost::new("localhost").unwrap();
    let expected = AppOptions {
        storage: StorageOptions {
            layout: test.layout.clone(),
            ..Default::default()
        },
        backend_host: BackendHost::new("127.0.0.1:1").unwrap(),
        enable_socket_server: false,
        enable_tcp_server: false,
        server: server::Options {
            tcp_port: 4321,
            ..Default::default()
        },
        enable_mqtt_worker: false,
        enable_poller: false,
        mqtt_worker: mqtt::Options {
            broker_address: ConnectAddress::new(broker, Protocol::SSL, 443).unwrap(),
            ..Default::default()
        },
        ..Default::default()
    };

    let options = build_app_options(&test.layout, custom_settings());

    assert_eq!(format!("{expected:?}"), format!("{options:?}"));
}

#[tokio::test]
async fn run_app_fails_when_the_app_cannot_start() {
    let test = TempLayout::empty("launch");
    let options = build_app_options(&test.layout, custom_settings());

    let outcome = run_app(options, std::future::pending()).await;

    assert_eq!(RunOutcome::Failed, outcome);
}

async fn up_to_date_layout() -> TempLayout {
    let test = activated_layout().await;
    disk::agent_version::write(&test.layout.agent_version(), version::VERSION)
        .await
        .unwrap();
    test
}

async fn activated_layout() -> TempLayout {
    let test = TempLayout::empty("launch");
    let auth = test.layout.auth();
    test_files::seed(&auth.private_key(), "private").await;
    test_files::seed(&auth.public_key(), "public").await;
    test
}

async fn write_settings(layout: &Layout, settings: &Settings) {
    files::write_json(&layout.settings(), settings, WriteOptions::default())
        .await
        .unwrap();
}

fn custom_settings() -> Settings {
    Settings {
        backend: disk::Backend {
            host: BackendHost::new("127.0.0.1:1").unwrap(),
        },
        mqtt_broker: disk::MQTTBroker {
            host: MqttHost::new("localhost").unwrap(),
        },
        enable_socket_server: false,
        enable_tcp_server: false,
        tcp_server: disk::settings::TCPServer { port: 4321 },
        enable_mqtt_worker: false,
        enable_poller: false,
        ..Default::default()
    }
}
