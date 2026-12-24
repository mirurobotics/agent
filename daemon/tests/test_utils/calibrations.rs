//! Calibration reports, layouts and uploaders shared by the calibration,
//! worker, service and server tests.

// standard crates
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

// internal crates
use super::filesys::dirs::TempDir;
use backend_api::models as backend_client;
use miru_daemon::calibrations::{
    Filter, LatestStore, Report, ReportMetadata, Sender, Uploader, UploaderArgs, UploaderOptions,
};
use miru_daemon::disk::layout::{CalibrationsLayout, LatestCalsLayout};
use miru_daemon::models::InstanceFormat;

// external crates
use chrono::{DateTime, Utc};
use uuid::Uuid;

/// Converts to the metadata of the fixture report for `slug`.
pub fn miru_calibration(slug: &str) -> backend_client::Calibration {
    backend_client::Calibration {
        id: format!("cal_{slug}"),
        report_id: report_id(slug),
        component_slug: slug.to_string(),
        format: backend_client::InstanceFormat::INSTANCE_FORMAT_JSON,
        reported_at: received_at().to_rfc3339(),
        ..backend_client::Calibration::default()
    }
}

pub fn reported(component: &str, role: Option<&str>, aspect: Option<&str>) -> ReportMetadata {
    ReportMetadata {
        report_id: Uuid::new_v4(),
        role: role.map(str::to_string),
        aspect: aspect.map(str::to_string),
        ..report(component).metadata
    }
}

/// Metadata for `slug` with every field set and the YAML format.
pub fn full_metadata(slug: &str) -> ReportMetadata {
    ReportMetadata {
        report_id: report_id(slug),
        component: slug.to_string(),
        format: InstanceFormat::Yaml,
        role: Some("aligner-1".to_string()),
        aspect: Some("pose".to_string()),
        serial_number: Some("SN-1".to_string()),
        reported_by: Some("Ada Lovelace".to_string()),
        deployment_id: Some("dpl_1".to_string()),
        reported_at: received_at(),
        invalidated_at: None,
    }
}

/// A sendable report told apart from others by its `component`.
pub fn report(slug: &str) -> Report {
    Report {
        metadata: ReportMetadata {
            report_id: report_id(slug),
            component: slug.to_string(),
            format: InstanceFormat::Json,
            role: None,
            aspect: None,
            serial_number: None,
            reported_by: None,
            deployment_id: None,
            reported_at: received_at(),
            invalidated_at: None,
        },
        data: r#"{"offset":[1,2,3]}"#.to_string(),
    }
}

/// When every fixture report was received.
pub fn received_at() -> DateTime<Utc> {
    DateTime::from_timestamp(1000, 0).unwrap()
}

/// The `report_id` of the fixture report for `slug`, the same on every call.
pub fn report_id(slug: &str) -> Uuid {
    let mut hasher = DefaultHasher::new();
    slug.hash(&mut hasher);
    Uuid::from_u64_pair(0, hasher.finish())
}

/// Returns once the worker has pruned the content no entry names.
pub async fn latest_store(dir: &TempDir, capacity: usize) -> LatestStore {
    let store = LatestStore::spawn(64, latest_cals_layout(dir), capacity).handle;
    // lint:allow(funccomment) — commands queue behind the prune, so any reply, even an error, means it ran
    let _ = store.list(&Filter::default()).await;
    store
}

/// Keeps its queue in memory and writes through to `latest`.
pub fn cal_uploader<S: Sender + 'static>(
    dir: &TempDir,
    sender: Arc<S>,
    options: UploaderOptions,
    latest: LatestStore,
) -> Uploader {
    let args = UploaderArgs {
        snapshot_file: None,
        reports: layout(dir).reports(),
        latest,
        sender,
        options,
        sleep_fn: tokio::time::sleep,
        now_fn: Utc::now,
    };
    Uploader::spawn(64, args).handle
}

/// The latest calibrations layout under `dir`.
pub fn latest_cals_layout(dir: &TempDir) -> LatestCalsLayout {
    layout(dir).latest()
}

/// The calibrations layout under `dir`.
pub fn layout(dir: &TempDir) -> CalibrationsLayout {
    CalibrationsLayout::new(dir.to_dir().subdir("calibrations"))
}
