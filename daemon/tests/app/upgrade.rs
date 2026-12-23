// standard crates
use std::future::pending;
use std::sync::{Arc, Mutex};
use std::time::Duration as StdDuration;

// internal crates
use crate::mocks::http_client::{network_err, Call, MockClient};
use crate::test_utils::filesys::{dirs as test_dirs, files as test_files};
use backend_api::models as backend_client;
use miru_daemon::app::upgrade::{needs_upgrade, reconcile, reconcile_impl, Outcome, Reconcile};
use miru_daemon::app::UpgradeErr;
use miru_daemon::crypt::rsa;
use miru_daemon::disk::{self, Backend, BackendHost, Layout, MQTTBroker, MqttHost, Settings};
use miru_daemon::filesys::{dirs, files, FileSysErr, Overwrite, PathExt, WriteOptions};
use miru_daemon::models::Device;
use miru_daemon::shutdown::Latch;

// external crates
use chrono::{Duration, Utc};
use tokio::sync::oneshot;

// ============================ TEST HARNESS ============================ //
async fn prepare_layout(name: &str) -> (Layout, test_dirs::TempDir) {
    let dir = test_dirs::temp(name).unwrap();
    let layout = Layout::new(dir.to_dir());

    let auth_dir = layout.auth();
    dirs::create_if_absent(&auth_dir.root).await.unwrap();
    rsa::gen_key_pair(
        rsa::KeySize::Rsa2048,
        &auth_dir.private_key(),
        &auth_dir.public_key(),
        Overwrite::Allow,
    )
    .await
    .unwrap();

    (layout, dir)
}

fn make_mock_client(device: backend_client::Device) -> Arc<MockClient> {
    Arc::new(MockClient {
        issue_device_token_fn: Box::new(|| {
            Ok(backend_client::TokenResponse {
                token: "mock.jwt.token".to_string(),
                expires_at: (Utc::now() + Duration::minutes(5)).to_rfc3339(),
            })
        }),
        get_device_fn: Mutex::new(Box::new(move || Ok(device.clone()))),
        ..MockClient::default()
    })
}

type PublicKey = String;
type PrivateKey = String;

async fn read_keys(layout: &Layout) -> (PrivateKey, PublicKey) {
    let auth_dir = layout.auth();
    let private = files::read_string(&auth_dir.private_key()).await.unwrap();
    let public = files::read_string(&auth_dir.public_key()).await.unwrap();
    (private, public)
}

fn backend_device(id: &str, name: &str) -> backend_client::Device {
    backend_client::Device {
        id: id.to_string(),
        name: name.to_string(),
        agent_version: Some("v0.0.0".to_string()),
        session_id: "ses_1".to_string(),
        ..backend_client::Device::default()
    }
}

async fn no_sleep(_: StdDuration) {}

// ============================ TESTS ============================ //
mod reconcile {
    use super::*;

    #[tokio::test]
    async fn is_noop_when_marker_matches() {
        let (layout, _tmp) = prepare_layout("upgrade_noop").await;

        disk::agent_version::write(&layout.agent_version(), "v1.0.0")
            .await
            .unwrap();

        let mock = make_mock_client(backend_device("dvc_1", "alpha"));
        let outcome =
            ready(reconcile(&layout, mock.as_ref(), "v1.0.0", no_sleep, &Latch::new()).await);

        assert!(!outcome.upgraded);
        assert_eq!(outcome.attempts, 0);
        assert_eq!(mock.num_get_device_calls(), 0);
        assert_eq!(mock.num_update_device_calls(), 0);
        assert_eq!(mock.call_count(Call::IssueDeviceToken), 0);
    }

    #[tokio::test]
    async fn rebootstraps_when_marker_missing() {
        let (layout, _tmp) = prepare_layout("upgrade_missing_marker").await;

        let (priv_before, pub_before) = read_keys(&layout).await;

        let mock = make_mock_client(backend_device("dvc_2", "beta"));
        let outcome =
            ready(reconcile(&layout, mock.as_ref(), "v0.9.0", no_sleep, &Latch::new()).await);

        assert!(outcome.upgraded);
        assert_eq!(outcome.attempts, 0);

        let marker = disk::agent_version::read(&layout.agent_version())
            .await
            .unwrap();
        assert_eq!(marker, Some("v0.9.0".to_string()));

        let (priv_after, pub_after) = read_keys(&layout).await;
        assert_eq!(priv_before, priv_after);
        assert_eq!(pub_before, pub_after);

        let on_disk_device = files::read_json::<Device>(&layout.device()).await.unwrap();
        assert_eq!(on_disk_device.id, "dvc_2");
        assert_eq!(on_disk_device.name, "beta");

        assert_eq!(mock.num_update_device_calls(), 1);
        assert!(mock.num_get_device_calls() >= 1);
    }

    #[tokio::test]
    async fn rebootstraps_when_marker_version_differs() {
        let (layout, _tmp) = prepare_layout("upgrade_old_marker").await;

        disk::agent_version::write(&layout.agent_version(), "v0.0.1")
            .await
            .unwrap();

        let mock = make_mock_client(backend_device("dvc_3", "gamma"));
        let outcome =
            ready(reconcile(&layout, mock.as_ref(), "v0.0.2", no_sleep, &Latch::new()).await);

        assert!(outcome.upgraded);
        assert_eq!(outcome.attempts, 0);

        let marker = disk::agent_version::read(&layout.agent_version())
            .await
            .unwrap();
        assert_eq!(marker, Some("v0.0.2".to_string()));
        assert_eq!(mock.num_update_device_calls(), 1);
    }

    #[tokio::test]
    async fn retries_until_get_device_succeeds() {
        let (layout, _tmp) = prepare_layout("upgrade_retry").await;

        let device = backend_device("dvc_4", "delta");
        let mock = make_mock_client(device.clone());

        let call_counter = Arc::new(Mutex::new(0u32));
        let counter_clone = call_counter.clone();
        let device_clone = device.clone();
        mock.set_get_device(move || {
            let mut call_count = counter_clone.lock().unwrap();
            *call_count += 1;
            if *call_count < 3 {
                Err(network_err())
            } else {
                Ok(device_clone.clone())
            }
        });

        let outcome =
            ready(reconcile(&layout, mock.as_ref(), "v1.2.3", no_sleep, &Latch::new()).await);

        assert!(outcome.upgraded);
        assert_eq!(outcome.attempts, 2);

        let marker = disk::agent_version::read(&layout.agent_version())
            .await
            .unwrap();
        assert_eq!(marker, Some("v1.2.3".to_string()));

        assert!(mock.num_get_device_calls() >= 3);
        assert_eq!(mock.num_update_device_calls(), 1);
    }

    #[tokio::test]
    async fn reports_attempts_and_recovers_after_failures() {
        let (layout, _tmp) = prepare_layout("reconcile_attempt_count").await;
        let device = backend_device("dvc_cs1", "counted");
        let mock = make_mock_client(device.clone());

        let call_counter = Arc::new(Mutex::new(0u32));
        let counter_clone = call_counter.clone();
        let device_clone = device.clone();
        mock.set_get_device(move || {
            let mut call_count = counter_clone.lock().unwrap();
            *call_count += 1;
            if *call_count <= 4 {
                Err(network_err())
            } else {
                Ok(device_clone.clone())
            }
        });

        let outcome =
            ready(reconcile(&layout, mock.as_ref(), "v9.9.9", no_sleep, &Latch::new()).await);

        assert!(outcome.upgraded);
        assert_eq!(outcome.attempts, 4);
        assert_eq!(mock.num_update_device_calls(), 1);
    }

    fn ready(result: Result<Reconcile, UpgradeErr>) -> Outcome {
        match result.unwrap() {
            Reconcile::Ready(outcome) => outcome,
            Reconcile::Stopped => panic!("expected Ready"),
        }
    }
}

#[path = "upgrade_reconcile_stop.rs"]
mod reconcile_stop;

mod needs_upgrade {
    use super::*;

    #[tokio::test]
    async fn returns_true_when_marker_missing() {
        let (layout, _tmp) = prepare_layout("needs_upgrade_missing").await;
        assert!(needs_upgrade(&layout, "v1.0.0").await);
    }

    #[tokio::test]
    async fn returns_false_when_marker_matches() {
        let (layout, _tmp) = prepare_layout("needs_upgrade_match").await;
        disk::agent_version::write(&layout.agent_version(), "v1.2.3")
            .await
            .unwrap();
        assert!(!needs_upgrade(&layout, "v1.2.3").await);
    }

    #[tokio::test]
    async fn returns_true_when_marker_differs() {
        let (layout, _tmp) = prepare_layout("needs_upgrade_differs").await;
        disk::agent_version::write(&layout.agent_version(), "v1.0.0")
            .await
            .unwrap();
        assert!(needs_upgrade(&layout, "v2.0.0").await);
    }

    #[tokio::test]
    async fn returns_true_when_read_errors() {
        let (layout, _tmp) = prepare_layout("needs_upgrade_read_err").await;
        test_files::block_with_dir(&layout.agent_version()).await;
        assert!(needs_upgrade(&layout, "v1.0.0").await);
    }
}

#[path = "upgrade_reconcile_impl.rs"]
mod reconcile_impl;
