//! Pulling the control plane's latest calibrations into a latest calibrations
//! store.

// standard crates
use std::sync::{Arc, Mutex};
use std::time::Duration;

// internal crates
use crate::mocks::http_client::{Call, MockClient};
use crate::test_utils::calibrations::{
    latest_cals_layout, latest_store, miru_calibration, report, report_id, reported,
};
use crate::test_utils::filesys::dirs as test_dirs;
use crate::test_utils::upload::token_manager;
use backend_api::models::CalibrationList;
use miru_daemon::authn::errors::{AuthnErr, MockError as AuthnMockError};
use miru_daemon::calibrations::{self, latest, CalibrationsErr, Filter, Report, ReportMetadata};
use miru_daemon::filesys::{files, WriteOptions};
use miru_daemon::http::{errors::MockErr, HTTPErr};

// external crates
use chrono::TimeDelta;
use tokio::time::Instant;

struct Fixture {
    dir: test_dirs::TempDir,
    client: MockClient,
}

impl Fixture {
    fn new() -> Self {
        Self {
            dir: test_dirs::temp("pull_latest_test").unwrap(),
            client: MockClient::default(),
        }
    }

    fn serve(&self, slugs: &[&str]) {
        let list = CalibrationList {
            data: slugs.iter().map(|slug| miru_calibration(slug)).collect(),
            ..CalibrationList::default()
        };
        self.client
            .set_list_latest_calibrations(move || Ok(list.clone()));
        self.client
            .set_get_calibration_content(|id| Ok(content(id)));
    }

    async fn pull(&self, capacity: usize) -> Result<(), CalibrationsErr> {
        let store = latest_store(&self.dir, capacity).await;
        calibrations::pull_latest(&store, &self.client, "tok").await
    }

    async fn entries(&self) -> Vec<ReportMetadata> {
        let store = latest_store(&self.dir, latest::DEFAULT_CAPACITY).await;
        store.list(&Filter::default()).await.unwrap()
    }
}

fn content(id: &str) -> String {
    format!("content of {id}")
}

fn mock_err() -> HTTPErr {
    HTTPErr::MockErr(MockErr {
        is_network_conn_err: false,
    })
}

#[tokio::test]
async fn writes_the_control_planes_latest_into_the_store() {
    let fixture = Fixture::new();
    fixture.serve(&["arm", "leg"]);

    fixture.pull(latest::DEFAULT_CAPACITY).await.unwrap();

    let expected = vec![report("arm").metadata, report("leg").metadata];
    assert_eq!(fixture.entries().await, expected);
    let store = latest_store(&fixture.dir, latest::DEFAULT_CAPACITY).await;
    let found = store.get(report_id("arm")).await.unwrap();
    let expected = Report {
        metadata: report("arm").metadata,
        data: content("cal_arm"),
    };
    assert_eq!(found, expected);
    assert_eq!(fixture.client.call_count(Call::GetCalibrationContent), 2);
    let requests = fixture.client.requests();
    assert!(requests
        .iter()
        .all(|request| request.token.as_deref() == Some("tok")));
    let expand = ("expand".to_string(), "reported_by".to_string());
    assert!(requests[0].query.contains(&expand));
}

async fn seed(fixture: &Fixture, entries: &[ReportMetadata]) {
    let store = latest_store(&fixture.dir, latest::DEFAULT_CAPACITY).await;
    for entry in entries {
        let data = format!("device's {}", entry.component);
        store.put(entry.clone(), &data).await.unwrap();
    }
    store.shutdown().await.unwrap();
}

fn reported_after(component: &str, secs: i64) -> ReportMetadata {
    let metadata = reported(component, None, None);
    ReportMetadata {
        reported_at: metadata.reported_at + TimeDelta::seconds(secs),
        ..metadata
    }
}

#[tokio::test]
async fn replaces_an_older_entry_for_a_key() {
    let fixture = Fixture::new();
    seed(&fixture, &[reported_after("arm", -1)]).await;
    fixture.serve(&["arm"]);

    fixture.pull(latest::DEFAULT_CAPACITY).await.unwrap();

    assert_eq!(fixture.entries().await, vec![report("arm").metadata]);
}

#[tokio::test]
async fn keeps_an_entry_as_new_or_newer_without_downloading() {
    let fixture = Fixture::new();
    let stored = vec![reported_after("arm", 0), reported_after("leg", 1)];
    seed(&fixture, &stored).await;
    fixture.serve(&["arm", "leg"]);

    fixture.pull(latest::DEFAULT_CAPACITY).await.unwrap();

    assert_eq!(fixture.entries().await, stored);
    assert_eq!(fixture.client.call_count(Call::GetCalibrationContent), 0);
}

fn left_arm_after(secs: i64) -> ReportMetadata {
    ReportMetadata {
        role: Some("left".to_string()),
        ..reported_after("arm", secs)
    }
}

#[tokio::test]
async fn replaces_an_older_entry_under_another_split() {
    let fixture = Fixture::new();
    seed(&fixture, &[left_arm_after(-1)]).await;
    fixture.serve(&["arm-left"]);

    fixture.pull(latest::DEFAULT_CAPACITY).await.unwrap();

    let arm_left = report("arm-left").metadata;
    assert_eq!(fixture.entries().await, std::slice::from_ref(&arm_left));
    let index_file = latest_cals_layout(&fixture.dir).index();
    let index: serde_json::Value = files::read_json(&index_file).await.unwrap();
    assert_eq!(index, serde_json::json!({ "entries": [arm_left] }));
}

#[tokio::test]
async fn keeps_newer_other_split_entry_without_downloading() {
    let fixture = Fixture::new();
    let stored = vec![left_arm_after(0)];
    seed(&fixture, &stored).await;
    fixture.serve(&["arm-left"]);

    fixture.pull(latest::DEFAULT_CAPACITY).await.unwrap();

    assert_eq!(fixture.entries().await, stored);
    assert_eq!(fixture.client.call_count(Call::GetCalibrationContent), 0);
}

#[tokio::test]
async fn keeps_keys_the_control_plane_does_not_have() {
    let fixture = Fixture::new();
    let leg = reported("leg", None, None);
    seed(&fixture, std::slice::from_ref(&leg)).await;
    fixture.serve(&["arm"]);

    fixture.pull(latest::DEFAULT_CAPACITY).await.unwrap();

    assert_eq!(fixture.entries().await, vec![report("arm").metadata, leg]);
}

#[tokio::test]
async fn writes_nothing_when_the_control_plane_is_empty() {
    let fixture = Fixture::new();
    fixture.serve(&[]);

    fixture.pull(latest::DEFAULT_CAPACITY).await.unwrap();

    assert!(fixture.entries().await.is_empty());
    assert_eq!(fixture.client.call_count(Call::GetCalibrationContent), 0);
}

#[tokio::test]
async fn more_keys_than_capacity_fail_the_call() {
    let fixture = Fixture::new();
    fixture.serve(&["arm", "leg"]);

    let result = fixture.pull(1).await;

    assert!(matches!(result, Err(CalibrationsErr::StoreFullErr(_))));
}

#[tokio::test]
async fn an_unreadable_store_fails_the_call() {
    let fixture = Fixture::new();
    let index = latest_cals_layout(&fixture.dir).index();
    files::write_string(&index, "not json", WriteOptions::OVERWRITE_ATOMIC)
        .await
        .unwrap();
    fixture.serve(&["arm"]);

    let result = fixture.pull(latest::DEFAULT_CAPACITY).await;

    assert!(matches!(result, Err(CalibrationsErr::FileSysErr(_))));
    assert_eq!(fixture.client.call_count(Call::GetCalibrationContent), 0);
}

#[tokio::test]
async fn a_failed_list_fails_the_call() {
    let fixture = Fixture::new();
    fixture
        .client
        .set_list_latest_calibrations(|| Err(mock_err()));

    let result = fixture.pull(latest::DEFAULT_CAPACITY).await;

    assert!(matches!(result, Err(CalibrationsErr::HTTPErr(_))));
    assert_eq!(fixture.client.call_count(Call::GetCalibrationContent), 0);
}

#[tokio::test]
async fn a_failed_download_fails_the_call() {
    let fixture = Fixture::new();
    fixture.serve(&["arm", "leg"]);
    fixture.client.set_get_calibration_content(|id| match id {
        "cal_leg" => Err(mock_err()),
        _ => Ok(content(id)),
    });

    let result = fixture.pull(latest::DEFAULT_CAPACITY).await;

    assert!(matches!(result, Err(CalibrationsErr::HTTPErr(_))));
}

const NETWORK: bool = true;
const OTHER: bool = false;

fn fail_lists(fixture: &Fixture, failures: &[bool]) -> Arc<Mutex<Vec<Instant>>> {
    let failures = failures.to_vec();
    let list = CalibrationList {
        data: vec![miru_calibration("arm")],
        ..CalibrationList::default()
    };
    let times = Arc::new(Mutex::new(Vec::new()));
    let listed = times.clone();
    fixture.client.set_list_latest_calibrations(move || {
        let mut listed = listed.lock().unwrap();
        listed.push(Instant::now());
        match failures.get(listed.len() - 1) {
            Some(&is_network_conn_err) => Err(HTTPErr::MockErr(MockErr {
                is_network_conn_err,
            })),
            None => Ok(list.clone()),
        }
    });
    fixture
        .client
        .set_get_calibration_content(|id| Ok(content(id)));
    times
}

fn gaps(times: &Mutex<Vec<Instant>>) -> Vec<Duration> {
    let times = times.lock().unwrap();
    times.windows(2).map(|pair| pair[1] - pair[0]).collect()
}

async fn pull_until_success(fixture: &Fixture) -> Vec<ReportMetadata> {
    let store = latest_store(&fixture.dir, latest::DEFAULT_CAPACITY).await;
    calibrations::pull_latest_until_success(&store, &fixture.client, token_manager().as_ref())
        .await;
    store.list(&Filter::default()).await.unwrap()
}

#[tokio::test(start_paused = true)]
async fn pull_until_success_doubles_wait_after_each_failure() {
    let fixture = Fixture::new();
    let times = fail_lists(&fixture, &[OTHER; 3]);

    let entries = pull_until_success(&fixture).await;

    assert_eq!(entries, vec![report("arm").metadata]);
    assert_eq!(gaps(&times), [10, 20, 40].map(Duration::from_secs));
}

#[tokio::test(start_paused = true)]
async fn pull_until_success_waits_at_most_an_hour() {
    let fixture = Fixture::new();
    let times = fail_lists(&fixture, &[OTHER; 11]);

    pull_until_success(&fixture).await;

    let gaps = gaps(&times);
    assert_eq!(gaps[8..], [2560, 3600, 3600].map(Duration::from_secs));
}

#[tokio::test(start_paused = true)]
async fn pull_until_success_waits_flat_10s_on_network_err() {
    let fixture = Fixture::new();
    // lint:allow(funccomment) — a pull lists three times on a network error
    let times = fail_lists(&fixture, &[NETWORK; 9]);

    let entries = pull_until_success(&fixture).await;

    assert_eq!(entries, vec![report("arm").metadata]);
    let between_pulls: Vec<_> = gaps(&times).into_iter().skip(2).step_by(3).collect();
    assert_eq!(between_pulls, [10, 10, 10].map(Duration::from_secs));
}

#[tokio::test(start_paused = true)]
async fn pull_until_success_does_not_count_network_errors() {
    let fixture = Fixture::new();
    let times = fail_lists(&fixture, &[NETWORK, NETWORK, NETWORK, OTHER]);

    pull_until_success(&fixture).await;

    assert_eq!(
        gaps(&times)[2..],
        [10, 10].map(Duration::from_secs),
        "a failure after a network error should wait the first backoff"
    );
}

#[tokio::test(start_paused = true)]
async fn pull_until_success_retries_after_a_token_failure() {
    let fixture = Fixture::new();
    fixture.serve(&["arm"]);
    let token_mngr = token_manager();
    token_mngr.fail_next_get_token(AuthnErr::MockError(AuthnMockError {
        is_network_conn_err: false,
        trace: miru_daemon::trace!(),
    }));
    let store = latest_store(&fixture.dir, latest::DEFAULT_CAPACITY).await;

    calibrations::pull_latest_until_success(&store, &fixture.client, token_mngr.as_ref()).await;

    let entries = store.list(&Filter::default()).await.unwrap();
    assert_eq!(entries, vec![report("arm").metadata]);
    assert_eq!(token_mngr.num_get_token_calls(), 2);
}
