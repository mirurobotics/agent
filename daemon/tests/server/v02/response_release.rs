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
