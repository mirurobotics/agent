// internal crates
use device_api_v03::models as openapi;
use miru_daemon::models::{
    Deployment, Device, DeviceStatus, DplActivity, DplErrStatus, DplTarget, FileRule,
    FileRuleRetention, FileRuleSource, FileRuleUpload, GitCommit, Release, UploadTimezone,
};
use miru_daemon::services::calibration::Created;
use miru_daemon::services::device::{SyncCode, SyncOutcome};
use miru_daemon::sync::syncer::State;

// external crates
use chrono::{DateTime, Duration, TimeZone, Utc};
use uuid::Uuid;

fn fixed_time() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2025, 6, 15, 12, 0, 0).unwrap()
}

pub mod device_response {
    use super::*;
    use miru_daemon::server::v03::response;

    #[test]
    fn converts_offline_device() {
        let now = fixed_time();
        let device = Device {
            last_synced_at: now - Duration::seconds(10),
            last_connected_at: now - Duration::seconds(20),
            last_disconnected_at: now - Duration::seconds(30),
            ..device_at(DeviceStatus::Offline, now)
        };

        let expected = openapi::Device {
            object: openapi::device::Object::Device,
            id: "dev-1".into(),
            name: "robot-1".into(),
            status: openapi::DeviceStatus::DEVICE_STATUS_OFFLINE,
            last_synced_secs_ago: Some(10),
            last_connected_secs_ago: Some(20),
            last_disconnected_secs_ago: Some(30),
        };

        assert_eq!(response::device(&device, now), expected);
    }

    #[test]
    fn converts_online_device() {
        let now = fixed_time();
        let device = device_at(DeviceStatus::Online, now);

        let actual = response::device(&device, now);
        assert_eq!(actual.status, openapi::DeviceStatus::DEVICE_STATUS_ONLINE);
    }

    #[test]
    fn reports_null_for_times_never_set() {
        let device = device_at(DeviceStatus::Online, DateTime::<Utc>::UNIX_EPOCH);

        let actual = response::device(&device, fixed_time());
        assert_eq!(device_times(&actual), (None, None, None));
    }

    fn device_times(device: &openapi::Device) -> (Option<i64>, Option<i64>, Option<i64>) {
        (
            device.last_synced_secs_ago,
            device.last_connected_secs_ago,
            device.last_disconnected_secs_ago,
        )
    }

    fn device_at(status: DeviceStatus, timestamp: DateTime<Utc>) -> Device {
        Device {
            id: "dev-1".into(),
            session_id: "sess-1".into(),
            name: "robot-1".into(),
            activated: true,
            status,
            last_synced_at: timestamp,
            last_connected_at: timestamp,
            last_disconnected_at: timestamp,
        }
    }
}

pub mod sync_response {
    use super::*;
    use miru_daemon::server::v03::response;

    #[test]
    fn converts_outcome_in_cooldown() {
        let now = fixed_time();
        let outcome = outcome(SyncCode::InCooldown, now + Duration::seconds(15));

        let expected = openapi::SyncResponse {
            code: openapi::SyncResult::SYNC_RESULT_IN_COOLDOWN,
            message: "sync message".into(),
            last_synced_secs_ago: Some(300),
            last_attempted_sync_secs_ago: 10,
            in_cooldown: true,
            cooldown_ends_in_secs: 15,
        };

        assert_eq!(response::sync(&outcome, now), expected);
    }

    #[test]
    fn converts_outcome_after_cooldown() {
        let now = fixed_time();
        let outcome = outcome(SyncCode::Success, now - Duration::seconds(1));

        let expected = openapi::SyncResponse {
            code: openapi::SyncResult::SYNC_RESULT_SUCCESS,
            message: "sync message".into(),
            last_synced_secs_ago: Some(300),
            last_attempted_sync_secs_ago: 10,
            in_cooldown: false,
            cooldown_ends_in_secs: 0,
        };

        assert_eq!(response::sync(&outcome, now), expected);
    }

    #[test]
    fn reports_null_last_synced_never_set() {
        let now = fixed_time();
        let mut outcome = outcome(SyncCode::Success, now);
        outcome.state.last_synced_at = DateTime::<Utc>::UNIX_EPOCH;

        let actual = response::sync(&outcome, now);
        assert_eq!(actual.last_synced_secs_ago, None);
    }

    fn outcome(code: SyncCode, cooldown_ends_at: DateTime<Utc>) -> SyncOutcome {
        let now = fixed_time();
        SyncOutcome {
            code,
            message: "sync message".into(),
            state: State {
                last_attempted_sync_at: now - Duration::seconds(10),
                last_synced_at: now - Duration::minutes(5),
                cooldown_ends_at,
                err_streak: 0,
            },
        }
    }
}

#[path = "response_deployment.rs"]
pub mod deployment_response;

#[path = "response_release.rs"]
pub mod release_response;

#[path = "response_file_rule.rs"]
pub mod file_rule_response;

#[path = "response_git_commit.rs"]
pub mod git_commit_response;

#[path = "response_event.rs"]
pub mod event_response;

#[path = "response_create_calibration.rs"]
pub mod create_calibration_response;

#[path = "response_latest_calibrations.rs"]
pub mod latest_calibrations_response;
