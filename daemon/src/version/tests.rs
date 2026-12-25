// internal crates
use crate::version::*;

#[test]
fn format_contains_version_and_commit() {
    let output = format();
    assert!(output.starts_with("Version: v"));
    assert!(output.contains("\nCommit: "));
}
