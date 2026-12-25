// standard crates
use std::process::Command;

// internal crates
use miru_daemon::version;

#[test]
fn version_is_printed_for_any_user() {
    let output = Command::new(env!("CARGO_BIN_EXE_miru-agent"))
        .arg("--version")
        .output()
        .unwrap();

    assert_eq!(Some(0), output.status.code());
    let expected = format!("{}\n", version::format());
    assert_eq!(expected, String::from_utf8(output.stdout).unwrap());
}

#[cfg(unix)]
#[test]
fn check_exits_1_unless_run_as_the_miru_user() {
    let output = Command::new(env!("CARGO_BIN_EXE_miru-agent"))
        .args(["provision", "--check"])
        .output()
        .unwrap();

    assert_eq!(Some(1), output.status.code());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("'miru'"), "{stderr}");
}
