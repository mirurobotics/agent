// internal crates
use super::*;

#[test]
fn converts_release_without_git_commit() {
    let now = fixed_time();
    let rls = Release {
        id: "rls-1".into(),
        version: "1.0.0".into(),
        git_commit_id: None,
        os: miru_daemon::models::Os::Linux,
        created_at: now,
        updated_at: now,
        file_rule_ids: Vec::new(),
    };

    let expected = openapi::Release {
        object: openapi::release::Object::Release,
        id: "rls-1".into(),
        version: "1.0.0".into(),
        git_commit_id: None,
        os: openapi::Os::OS_LINUX,
        file_rule_ids: Vec::new(),
        created_at: now.to_rfc3339(),
    };

    let sdk: openapi::Release = (&rls).into();
    assert_eq!(sdk, expected);
}

#[test]
fn converts_release_with_git_commit() {
    let now = fixed_time();
    let rls = Release {
        id: "rls-2".into(),
        version: "2.0.0".into(),
        git_commit_id: Some("gc-1".into()),
        os: miru_daemon::models::Os::Linux,
        created_at: now,
        updated_at: now,
        file_rule_ids: Vec::new(),
    };

    let expected = openapi::Release {
        object: openapi::release::Object::Release,
        id: "rls-2".into(),
        version: "2.0.0".into(),
        git_commit_id: Some("gc-1".into()),
        os: openapi::Os::OS_LINUX,
        file_rule_ids: Vec::new(),
        created_at: now.to_rfc3339(),
    };

    let sdk: openapi::Release = (&rls).into();
    assert_eq!(sdk, expected);
}

#[test]
fn converts_release_with_file_rule_ids() {
    let now = fixed_time();
    let rls = Release {
        id: "rls-3".into(),
        version: "3.0.0".into(),
        git_commit_id: None,
        os: miru_daemon::models::Os::Windows,
        created_at: now,
        updated_at: now,
        file_rule_ids: vec!["fr-1".into(), "fr-2".into()],
    };

    let expected = openapi::Release {
        object: openapi::release::Object::Release,
        id: "rls-3".into(),
        version: "3.0.0".into(),
        git_commit_id: None,
        os: openapi::Os::OS_WINDOWS,
        file_rule_ids: vec!["fr-1".into(), "fr-2".into()],
        created_at: now.to_rfc3339(),
    };

    let sdk: openapi::Release = (&rls).into();
    assert_eq!(sdk, expected);
}

#[test]
fn converts_git_commit() {
    let now = fixed_time();
    let git_commit = GitCommit {
        id: "gc-1".into(),
        sha: "abc123def456".into(),
        message: "feat: add new feature".into(),
        repository_owner: "owner".into(),
        repository_name: "repo".into(),
        repository_type: "github".into(),
        repository_url: "https://github.com/owner/repo".into(),
        commit_url: "https://github.com/owner/repo/commit/abc123".into(),
        created_at: now,
    };

    let expected = openapi::GitCommit {
        object: openapi::git_commit::Object::GitCommit,
        id: "gc-1".into(),
        sha: "abc123def456".into(),
        message: "feat: add new feature".into(),
        commit_url: "https://github.com/owner/repo/commit/abc123".into(),
        created_at: now.to_rfc3339(),
    };

    let sdk: openapi::GitCommit = (&git_commit).into();
    assert_eq!(sdk, expected);
}

#[test]
fn converts_upload_rule_with_retention() {
    let now = fixed_time();
    let rule = rule(
        Some(upload()),
        Some(FileRuleRetention {
            require_upload: Some(true),
            ttl_secs: 3600,
        }),
    );

    let expected = openapi::BaseFileRule {
        object: openapi::base_file_rule::Object::FileRule,
        id: "fr-1".into(),
        name: "logs".into(),
        digest: "digest-1".into(),
        os: openapi::Os::OS_WINDOWS,
        source: Box::new(openapi::FileRuleSource {
            glob: "/var/log/app/*.log".into(),
            stability_window_secs: 30,
        }),
        upload: Some(Box::new(openapi::FileRuleUpload {
            upload_collection_id: "uc-1".into(),
            upload_collection_name: "logs".into(),
            bucket_id: "bkt-1".into(),
            bucket_name: "fleet-logs".into(),
            path: "robots/".into(),
            timezone: openapi::FileRuleUploadTimezone::FILE_RULE_UPLOAD_TIMEZONE_DEVICE,
            bundle: Some(vec!["robot".into()]),
        })),
        retention: Some(Box::new(openapi::FileRuleRetention {
            require_upload: Some(true),
            ttl_secs: 3600,
        })),
        created_at: now.to_rfc3339(),
        updated_at: now.to_rfc3339(),
    };

    let sdk: openapi::BaseFileRule = (&rule).into();
    assert_eq!(sdk, expected);
}

#[test]
fn converts_upload_rule_with_best_effort_retention() {
    let rule = rule(
        Some(upload()),
        Some(FileRuleRetention {
            require_upload: Some(false),
            ttl_secs: 60,
        }),
    );

    let expected = openapi::FileRuleRetention {
        require_upload: Some(false),
        ttl_secs: 60,
    };

    let sdk: openapi::BaseFileRule = (&rule).into();
    assert_eq!(sdk.retention, Some(Box::new(expected)));
}

#[test]
fn converts_retention_only_rule_omits_require_upload() {
    let rule = rule(
        None,
        Some(FileRuleRetention {
            require_upload: None,
            ttl_secs: 0,
        }),
    );

    let expected = openapi::FileRuleRetention {
        require_upload: None,
        ttl_secs: 0,
    };

    let sdk: openapi::BaseFileRule = (&rule).into();
    assert!(sdk.upload.is_none());
    assert_eq!(sdk.retention, Some(Box::new(expected)));

    let json = serde_json::to_value(&sdk).unwrap();
    assert!(json.get("upload").is_none());
    assert!(json["retention"].get("require_upload").is_none());
}

#[test]
fn converts_rule_without_retention() {
    let rule = rule(Some(upload()), None);

    let sdk: openapi::BaseFileRule = (&rule).into();
    assert!(sdk.retention.is_none());
    assert!(serde_json::to_value(&sdk)
        .unwrap()
        .get("retention")
        .is_none());
}

#[test]
fn saturates_ttl_secs_above_i64_max() {
    let rule = rule(
        None,
        Some(FileRuleRetention {
            require_upload: Some(false),
            ttl_secs: u64::MAX,
        }),
    );

    let sdk: openapi::BaseFileRule = (&rule).into();
    assert_eq!(sdk.retention.unwrap().ttl_secs, i64::MAX);
}

fn rule(upload: Option<FileRuleUpload>, retention: Option<FileRuleRetention>) -> FileRule {
    let now = fixed_time();
    FileRule {
        id: "fr-1".into(),
        name: "logs".into(),
        digest: "digest-1".into(),
        os: miru_daemon::models::Os::Windows,
        source: FileRuleSource {
            glob: "/var/log/app/*.log".into(),
            stability_window_secs: 30,
        },
        upload,
        retention,
        created_at: now,
        updated_at: now,
    }
}

fn upload() -> FileRuleUpload {
    FileRuleUpload {
        upload_collection_id: "uc-1".into(),
        upload_collection_name: "logs".into(),
        bucket_id: "bkt-1".into(),
        bucket_name: "fleet-logs".into(),
        path: "robots/".into(),
        timezone: UploadTimezone::Device,
        bundle: Some(vec!["robot".into()]),
    }
}
