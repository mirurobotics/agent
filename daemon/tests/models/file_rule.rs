// internal crates
use backend_api::models as backend_client;
use miru_daemon::models::{
    FileRule, FileRuleRetention, FileRuleSource, FileRuleUpload, Os, UploadTimezone,
};

// external crates
use chrono::{DateTime, Utc};
use serde_json::json;

// harness
use crate::models::harnesses::{
    serde_tests, status_enum_tests, ModelFixture, OptionalField, RequiredField, StatusCase,
    StatusEnumFixture,
};

#[path = "file_rule_from_backend.rs"]
mod from_backend;

// ─── fixture ─────────────────────────────────────────────────────────────────
impl ModelFixture for FileRule {
    fn required_fields() -> Vec<RequiredField> {
        vec![
            RequiredField {
                key: "id",
                value: json!("file_rule_123"),
            },
            RequiredField {
                key: "name",
                value: json!("camera-logs"),
            },
            RequiredField {
                key: "digest",
                value: json!("sha256:abc123"),
            },
            RequiredField {
                key: "source",
                value: json!({
                    "glob": "/data/*.mcap",
                    "stability_window_secs": 30,
                }),
            },
        ]
    }

    fn optional_fields() -> Vec<OptionalField> {
        vec![
            OptionalField {
                key: "os",
                value: json!(not_host_os()),
                default_value: json!(Os::HOST),
            },
            OptionalField {
                key: "upload",
                value: json!({
                    "upload_collection_id": "upl_col_123",
                    "upload_collection_name": "camera-logs",
                    "bucket_id": "buck_123",
                    "bucket_name": "my-bucket",
                    "path": "{device_id}/logs",
                    "timezone": "device",
                }),
                default_value: json!(null),
            },
            OptionalField {
                key: "retention",
                value: json!({
                    "require_upload": true,
                    "ttl_secs": 0,
                }),
                default_value: json!(null),
            },
            OptionalField {
                key: "created_at",
                value: json!("2023-11-14T22:13:20Z"),
                default_value: json!("1970-01-01T00:00:00Z"),
            },
            OptionalField {
                key: "updated_at",
                value: json!("2023-11-14T22:15:00Z"),
                default_value: json!("1970-01-01T00:00:00Z"),
            },
        ]
    }
}

// a value distinct from the host fallback, so the test sees the field being read
fn not_host_os() -> Os {
    match Os::HOST {
        Os::Linux => Os::Windows,
        Os::Windows => Os::Linux,
    }
}

serde_tests!(FileRule);

#[test]
fn defaults() {
    let actual = FileRule::default();

    let id = actual.id.clone();
    assert!(id.starts_with("unknown-"));

    let expected = FileRule {
        id,
        name: String::new(),
        digest: String::new(),
        os: Os::HOST,
        source: FileRuleSource::default(),
        upload: None,
        retention: None,
        created_at: DateTime::<Utc>::UNIX_EPOCH,
        updated_at: DateTime::<Utc>::UNIX_EPOCH,
    };
    assert_eq!(actual, expected);
}

// ─── retention defaults ─────────────────────────────────────────────────────
#[test]
fn retention_default() {
    assert_eq!(
        FileRuleRetention::default(),
        FileRuleRetention {
            require_upload: None,
            ttl_secs: 0,
        }
    );
}

#[test]
fn requires_upload() {
    for (require_upload, expected) in [(Some(true), true), (Some(false), false), (None, false)] {
        let retention = FileRuleRetention {
            require_upload,
            ttl_secs: 0,
        };
        assert_eq!(retention.requires_upload(), expected, "{require_upload:?}");
    }
}

// ─── upload timezone ────────────────────────────────────────────────────────
impl StatusEnumFixture for UploadTimezone {
    type Backend = backend_client::FileRuleUploadTimezone;

    fn cases() -> Vec<StatusCase<Self>> {
        vec![
            StatusCase {
                variant: UploadTimezone::Utc,
                wire: "utc",
                backend: backend_client::FileRuleUploadTimezone::FILE_RULE_UPLOAD_TIMEZONE_UTC,
            },
            StatusCase {
                variant: UploadTimezone::Device,
                wire: "device",
                backend: backend_client::FileRuleUploadTimezone::FILE_RULE_UPLOAD_TIMEZONE_DEVICE,
            },
        ]
    }
}

status_enum_tests!(UploadTimezone, backend);

#[test]
fn an_upload_cached_without_a_timezone_is_utc() {
    let upload: FileRuleUpload = serde_json::from_value(json!({
        "upload_collection_id": "upl_col_123",
        "upload_collection_name": "camera-logs",
        "bucket_id": "buck_123",
        "bucket_name": "my-bucket",
        "path": "{device_id}/logs",
    }))
    .unwrap();

    assert_eq!(upload.timezone, UploadTimezone::Utc);
}
