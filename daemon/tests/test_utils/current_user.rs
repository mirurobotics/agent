#[cfg(unix)]
pub fn current_user_name() -> String {
    let user = nix::unistd::User::from_uid(nix::unistd::geteuid());
    user.unwrap().unwrap().name
}

#[cfg(windows)]
pub fn current_user_name() -> String {
    "any-user".to_string()
}
