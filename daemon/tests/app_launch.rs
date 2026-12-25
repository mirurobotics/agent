// standard crates
use std::{fs, path::Path, time::Duration};

// internal crates
use miru_daemon::app::launch::launch;
use miru_daemon::disk::{self, settings::TCPServer, Layout, Settings};
use miru_daemon::filesys::{files, Dir, PathExt, WriteOptions};
use miru_daemon::logs;
use miru_daemon::models::Device;
use miru_daemon::network::BackendHost;
use miru_daemon::shutdown::{Latch, RunOutcome};
use miru_daemon::version;

const DEBUG_PROBE: &str = "logged at debug level";

#[tokio::test]
async fn launch_applies_settings_and_runs_until_shutdown() {
    std::env::remove_var("RUST_LOG");
    let root = tempfile::tempdir().unwrap();
    let layout = Layout::new(Dir::new(root.path().join("state")));
    seed_offline_device(&layout).await;
    let new_log_options = || logs::Options {
        stdout: false,
        log_dir: root.path().join("logs"),
        ..Default::default()
    };

    let latch = Latch::new();
    let stop_once_serving = async {
        while !layout.device_api().exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tracing::debug!("{DEBUG_PROBE}");
        latch.trigger();
    };
    let running = launch(&layout, new_log_options(), latch.clone());
    let both = async { tokio::join!(running, stop_once_serving).0 };
    let outcome = tokio::time::timeout(Duration::from_secs(60), both).await;
    assert_eq!(RunOutcome::Completed, outcome.unwrap());
    assert!(!layout.device_api().exists());
    assert!(read_logs(&root.path().join("logs")).contains(DEBUG_PROBE));

    let outcome = launch(&layout, new_log_options(), latch).await;
    assert_eq!(RunOutcome::Failed, outcome, "logging is already set up");
}

fn read_logs(dir: &Path) -> String {
    let entries = fs::read_dir(dir).unwrap();
    entries
        .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect()
}

async fn seed_offline_device(layout: &Layout) {
    let opts = WriteOptions::default();
    let auth = layout.auth();
    for key in [auth.private_key(), auth.public_key()] {
        files::write_string(&key, "test", opts).await.unwrap();
    }
    disk::agent_version::write(&layout.agent_version(), version::VERSION)
        .await
        .unwrap();
    files::write_json(&layout.device(), &Device::default(), opts)
        .await
        .unwrap();
    let settings = Settings {
        log_level: logs::LogLevel::Debug,
        backend: disk::Backend {
            host: BackendHost::new("127.0.0.1:1").unwrap(),
        },
        enable_socket_server: false,
        enable_tcp_server: true,
        tcp_server: TCPServer { port: 0 },
        enable_mqtt_worker: false,
        enable_poller: false,
        ..Default::default()
    };
    files::write_json(&layout.settings(), &settings, opts)
        .await
        .unwrap();
}
