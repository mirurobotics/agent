pub mod access;
pub mod dirs;
pub mod files;

// standard crates
use std::path::PathBuf;

// internal crates
use miru_daemon::filesys::File;

/// Not `is_absolute()` on Windows; only for a raw `PathBuf` that is compared or displayed.
pub fn abs_path(path: &str) -> PathBuf {
    let mut out = PathBuf::from(std::path::MAIN_SEPARATOR_STR);
    for part in path.split('/').filter(|part| !part.is_empty()) {
        out.push(part);
    }
    out
}

/// A file that does not exist on any host.
pub fn missing_file() -> File {
    File::new("/nonexistent/definitely/not/here.bin")
}
