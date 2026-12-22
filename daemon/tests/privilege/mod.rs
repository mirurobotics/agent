// internal crates
use miru_daemon::errors::Trace;
use miru_daemon::privilege;
use miru_daemon::privilege::PrivilegeErr;

#[test]
fn verify_effective_user_rejects_others_when_not_root() {
    // The CI runner / dev machine is not root and is not the `miru` user, so
    // the entry point must reject the run with WrongUser. The root and
    // already-miru branches are covered by the smoke-test steps in the plan.
    let err = privilege::verify_effective_user("miru")
        .expect_err("non-root, non-miru user must be rejected");
    match err {
        PrivilegeErr::WrongUser {
            expected,
            actual_uid,
            argv0,
            ..
        } => {
            assert_eq!(expected, "miru");
            let real_uid = nix::unistd::getuid().as_raw();
            assert_eq!(actual_uid, real_uid);
            assert!(!argv0.is_empty());
        }
        // `UserNotFound` is also acceptable on a Linux host that lacks a
        // `miru` passwd entry (e.g. a vanilla CI runner). Both branches
        // demonstrate the entry point refuses to silently proceed.
        PrivilegeErr::UserNotFound { name, .. } => {
            assert_eq!(name, "miru");
        }
        other => panic!("expected WrongUser or UserNotFound, got {other:?}"),
    }
}

#[test]
fn verify_effective_user_is_noop_for_target_user() {
    let euid = nix::unistd::geteuid();
    let user = nix::unistd::User::from_uid(euid)
        .expect("look up the effective user")
        .expect("the effective user has a passwd entry");
    privilege::verify_effective_user(&user.name)
        .expect("verify_effective_user on current effective user is a no-op");
}

#[test]
fn privilege_err_display_messages_are_human_readable() {
    let user_not_found = PrivilegeErr::UserNotFound {
        name: "miru".to_string(),
        trace: dummy_trace(),
    };
    let message = format!("{user_not_found}");
    assert!(message.contains("miru"));
    assert!(message.contains("not found"));

    let wrong_user = PrivilegeErr::WrongUser {
        expected: "miru".to_string(),
        actual_uid: 1000,
        actual_gid: 1001,
        expected_uid: 999,
        expected_gid: 998,
        argv0: "/usr/sbin/miru-agent".to_string(),
        trace: dummy_trace(),
    };
    let message = format!("{wrong_user}");
    assert!(message.contains("miru"));
    assert!(message.contains("uid 1000"));
    assert!(message.contains("gid 1001"));
    assert!(message.contains("expected uid 999"));
    assert!(message.contains("gid 998"));
    assert!(message.contains("/usr/sbin/miru-agent"));
    assert!(message.contains("sudo -u miru /usr/sbin/miru-agent"));

    let syscall = PrivilegeErr::Syscall {
        call: "setuid",
        errno: nix::errno::Errno::EPERM,
        trace: dummy_trace(),
    };
    let message = format!("{syscall}");
    assert!(message.contains("setuid"));
    assert!(message.contains("EPERM"));
}

fn dummy_trace() -> Box<Trace> {
    Box::new(Trace {
        file: file!(),
        line: line!(),
        backtrace: std::backtrace::Backtrace::disabled(),
    })
}
