// internal crates
pub mod errors;
pub use self::errors::PrivilegeErr;
#[cfg(unix)]
use crate::trace;

// external crates
#[cfg(unix)]
use nix::errno::Errno;
#[cfg(unix)]
use nix::unistd::{Gid, Uid, User};

/// On Windows the installer's service account and NTFS ACLs own this check, so only warn.
#[cfg(windows)]
pub fn verify_effective_user(_name: &str) -> Result<(), PrivilegeErr> {
    tracing::warn!("effective-user verification is not supported on windows; skipping");
    Ok(())
}

/// Fails unless both euid and egid match the passwd entry for `name`.
#[cfg(unix)]
pub fn verify_effective_user(name: &str) -> Result<(), PrivilegeErr> {
    let user = found_user(name, User::from_name(name))?;
    let euid = nix::unistd::geteuid();
    let egid = nix::unistd::getegid();
    let argv0 = std::env::args()
        .next()
        .unwrap_or_else(|| "miru-agent".into());
    verify(euid, egid, &user, name, argv0)
}

#[cfg(unix)]
fn found_user(name: &str, lookup: nix::Result<Option<User>>) -> Result<User, PrivilegeErr> {
    let not_found = || PrivilegeErr::UserNotFound {
        name: name.to_string(),
        trace: trace!(),
    };
    match lookup {
        Ok(Some(user)) => Ok(user),
        Ok(None) => Err(not_found()),
        Err(Errno::ENOENT | Errno::ESRCH) => Err(not_found()),
        Err(err) => Err(PrivilegeErr::Syscall {
            call: "getpwnam_r",
            errno: err,
            trace: trace!(),
        }),
    }
}

#[cfg(unix)]
fn verify(
    euid: Uid,
    egid: Gid,
    user: &User,
    name: &str,
    argv0: String,
) -> Result<(), PrivilegeErr> {
    if user.uid != euid || user.gid != egid {
        return Err(PrivilegeErr::WrongUser {
            expected: name.to_string(),
            actual_uid: euid.as_raw(),
            actual_gid: egid.as_raw(),
            expected_uid: user.uid.as_raw(),
            expected_gid: user.gid.as_raw(),
            argv0,
            trace: trace!(),
        });
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests;
