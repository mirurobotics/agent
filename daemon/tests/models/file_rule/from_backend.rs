// internal crates
use super::*;

#[test]
fn from_backend() {
    let created = Utc::now();
    let updated = Utc::now();
    let backend = backend_rule(
        &created.to_rfc3339(),
        &updated.to_rfc3339(),
        Some(backend_upload()),
        Some(backend_client::FileRuleRetention {
            require_upload: Some(true),
            ttl_secs: 3600,
        }),
    );

    let actual: FileRule = backend.into();
    let expected = FileRule {
        id: "file_rule_123".to_string(),
        name: "camera-logs".to_string(),
        digest: "sha256:abc123".to_string(),
        os: Os::Windows,
        source: FileRuleSource {
            glob: "/data/*.mcap".to_string(),
            stability_window_secs: 30,
        },
        upload: Some(FileRuleUpload {
            upload_collection_id: "upl_col_123".to_string(),
            upload_collection_name: "camera-logs".to_string(),
            bucket_id: "buck_123".to_string(),
            bucket_name: "my-bucket".to_string(),
            path: "{device_id}/logs".to_string(),
            timezone: UploadTimezone::Device,
            bundle: Some(vec!["camera".to_string()]),
        }),
        retention: Some(FileRuleRetention {
            require_upload: Some(true),
            ttl_secs: 3600,
        }),
        created_at: created,
        updated_at: updated,
    };
    assert_eq!(actual, expected); // lint:allow(field-by-field-assert)
}

#[test]
fn from_backend_no_upload_or_retention() {
    let created = Utc::now();
    let updated = Utc::now();
    let backend = backend_rule(&created.to_rfc3339(), &updated.to_rfc3339(), None, None);

    let actual: FileRule = backend.into();
    let expected = FileRule {
        id: "file_rule_123".to_string(),
        name: "camera-logs".to_string(),
        digest: "sha256:abc123".to_string(),
        os: Os::Windows,
        source: FileRuleSource {
            glob: "/data/*.mcap".to_string(),
            stability_window_secs: 30,
        },
        upload: None,
        retention: None,
        created_at: created,
        updated_at: updated,
    };
    assert_eq!(actual, expected); // lint:allow(field-by-field-assert)
}

#[test]
fn from_backend_absent_require_upload_stays_absent() {
    let now = Utc::now().to_rfc3339();
    let backend = backend_rule(
        &now,
        &now,
        None,
        Some(backend_client::FileRuleRetention {
            require_upload: None,
            ttl_secs: 60,
        }),
    );

    let rule: FileRule = backend.into();
    assert_eq!(
        rule.retention,
        Some(FileRuleRetention {
            require_upload: None,
            ttl_secs: 60,
        })
    );
}

#[test]
fn from_backend_negative_ttl_secs_clamps_to_zero() {
    let now = Utc::now().to_rfc3339();
    let backend = backend_rule(
        &now,
        &now,
        Some(backend_upload()),
        Some(backend_client::FileRuleRetention {
            require_upload: Some(true),
            ttl_secs: -1,
        }),
    );

    let rule: FileRule = backend.into();
    assert_eq!(
        rule.retention,
        Some(FileRuleRetention {
            require_upload: Some(true),
            ttl_secs: 0,
        })
    );
}

#[test]
fn from_backend_zero_ttl_secs_is_preserved() {
    let now = Utc::now().to_rfc3339();
    let backend = backend_rule(
        &now,
        &now,
        Some(backend_upload()),
        Some(backend_client::FileRuleRetention {
            require_upload: Some(false),
            ttl_secs: 0,
        }),
    );

    let rule: FileRule = backend.into();
    assert_eq!(
        rule.retention,
        Some(FileRuleRetention {
            require_upload: Some(false),
            ttl_secs: 0,
        })
    );
}

#[test]
fn from_backend_invalid_dates() {
    let backend = backend_rule("not-a-date", "also-not-a-date", None, None);

    let rule: FileRule = backend.into();
    assert_eq!(rule.id, "file_rule_123");
    assert_eq!(rule.created_at, DateTime::<Utc>::UNIX_EPOCH);
    assert_eq!(rule.updated_at, DateTime::<Utc>::UNIX_EPOCH);
}

fn backend_rule(
    created_at: &str,
    updated_at: &str,
    upload: Option<backend_client::FileRuleUpload>,
    retention: Option<backend_client::FileRuleRetention>,
) -> backend_client::BaseFileRule {
    backend_client::BaseFileRule {
        object: backend_client::base_file_rule::Object::FileRule,
        id: "file_rule_123".to_string(),
        name: "camera-logs".to_string(),
        digest: "sha256:abc123".to_string(),
        os: backend_client::Os::OS_WINDOWS,
        source: Box::new(backend_client::FileRuleSource {
            glob: "/data/*.mcap".to_string(),
            stability_window_secs: 30,
        }),
        upload: upload.map(Box::new),
        retention: retention.map(Box::new),
        created_at: created_at.to_string(),
        updated_at: updated_at.to_string(),
    }
}

fn backend_upload() -> backend_client::FileRuleUpload {
    backend_client::FileRuleUpload {
        upload_collection_id: "upl_col_123".to_string(),
        upload_collection_name: "camera-logs".to_string(),
        bucket_id: "buck_123".to_string(),
        bucket_name: "my-bucket".to_string(),
        path: "{device_id}/logs".to_string(),
        timezone: backend_client::FileRuleUploadTimezone::FILE_RULE_UPLOAD_TIMEZONE_DEVICE,
        bundle: Some(vec!["camera".to_string()]),
    }
}
