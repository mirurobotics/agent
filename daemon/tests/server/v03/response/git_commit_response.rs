// internal crates
use super::*;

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
