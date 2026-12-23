// internal crates
use device_api_v02::models as openapi;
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

    #[test]
    fn converts_offline_device() {
        let now = fixed_time();
        let device = Device {
            id: "dev-1".into(),
            session_id: "sess-1".into(),
            name: "robot-1".into(),
            activated: false,
            status: DeviceStatus::Offline,
            last_synced_at: now,
            last_connected_at: now,
            last_disconnected_at: now,
        };

        let expected = openapi::Device {
            object: openapi::device::Object::Device,
            id: "dev-1".into(),
            name: "robot-1".into(),
            status: openapi::DeviceStatus::DEVICE_STATUS_OFFLINE,
            last_synced_at: now.to_rfc3339(),
            last_connected_at: now.to_rfc3339(),
            last_disconnected_at: now.to_rfc3339(),
        };

        let sdk: openapi::Device = (&device).into();
        assert_eq!(sdk, expected);
    }

    #[test]
    fn converts_online_device() {
        let now = fixed_time();
        let device = Device {
            id: "dev-2".into(),
            session_id: "sess-2".into(),
            name: "robot-2".into(),
            activated: true,
            status: DeviceStatus::Online,
            last_synced_at: now,
            last_connected_at: now,
            last_disconnected_at: now,
        };

        let expected = openapi::Device {
            object: openapi::device::Object::Device,
            id: "dev-2".into(),
            name: "robot-2".into(),
            status: openapi::DeviceStatus::DEVICE_STATUS_ONLINE,
            last_synced_at: now.to_rfc3339(),
            last_connected_at: now.to_rfc3339(),
            last_disconnected_at: now.to_rfc3339(),
        };

        let sdk: openapi::Device = (&device).into();
        assert_eq!(sdk, expected);
    }
}

pub mod sync_device_response {
    use super::*;

    #[test]
    fn converts_state_not_in_cooldown() {
        let epoch = DateTime::<Utc>::UNIX_EPOCH;
        let wire_code = openapi::SyncDeviceResult::SYNC_DEVICE_RESULT_SUCCESS;

        let sdk: openapi::SyncDeviceResponse = (&outcome(SyncCode::Success, epoch)).into();
        assert_eq!(sdk, expected(wire_code, epoch, false));
    }

    #[test]
    fn converts_state_in_cooldown() {
        let cooldown_ends_at = Utc::now() + Duration::days(1);
        let wire_code = openapi::SyncDeviceResult::SYNC_DEVICE_RESULT_IN_COOLDOWN;

        let sdk: openapi::SyncDeviceResponse =
            (&outcome(SyncCode::InCooldown, cooldown_ends_at)).into();
        assert_eq!(sdk, expected(wire_code, cooldown_ends_at, true));
    }

    fn expected(
        code: openapi::SyncDeviceResult,
        cooldown_ends_at: DateTime<Utc>,
        in_cooldown: bool,
    ) -> openapi::SyncDeviceResponse {
        let now = fixed_time();
        openapi::SyncDeviceResponse {
            code,
            message: "sync message".into(),
            last_synced_at: (now - Duration::minutes(5)).to_rfc3339(),
            last_attempted_sync_at: now.to_rfc3339(),
            in_cooldown,
            cooldown_ends_at: cooldown_ends_at.to_rfc3339(),
        }
    }

    fn outcome(code: SyncCode, cooldown_ends_at: DateTime<Utc>) -> SyncOutcome {
        let now = fixed_time();
        SyncOutcome {
            code,
            message: "sync message".into(),
            state: State {
                last_attempted_sync_at: now,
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
