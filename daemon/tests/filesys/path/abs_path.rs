// Relative cases from path-clean
// (https://github.com/danreeves/path-clean). Rooted `/` and `\\` tables
// stay per-OS: a `/` literal is not absolute on Windows.

// internal crates
use super::*;

#[test]
fn empty_path_is_current_dir() {
    assert_eq!(&abs(""), current().path());
}

#[test]
fn abs_paths_dont_change() {
    let root = host_root();
    for expected in [
        root.clone(),
        root.join("another").join("one"),
        root.join("bronny").join("james"),
    ] {
        assert_eq!(abs(&expected), expected);
    }
}

#[test]
fn replace_multiple_slashes() {
    let cwd = current();
    let cwd_path = cwd.path();
    assert_eq!(abs(".//"), cwd_path.clone());
    assert_eq!(abs("..//"), path::clean(cwd.parent().unwrap().path()));
    assert_eq!(abs("././/./"), cwd_path.clone());
    assert_eq!(abs("path//to///thing"), cwd_path.join("path/to/thing"));
}

#[cfg(windows)]
#[test]
fn replace_multiple_backslashes() {
    let cwd = current();
    let cwd_path = cwd.path();
    assert_eq!(abs(r".\\"), cwd_path.clone());
    assert_eq!(abs(r"..\\"), path::clean(cwd.parent().unwrap().path()));
    assert_eq!(abs(r".\.\.\\."), cwd_path.clone());
    assert_eq!(abs(r"path\\to\\\thing"), cwd_path.join(r"path\to\thing"));
}

#[test]
fn eliminate_current_dir() {
    let cwd = current().path().clone();
    assert_eq!(abs("./"), cwd);
    assert_eq!(abs("./test"), cwd.join("test"));
    assert_eq!(abs("./test/./path"), cwd.join("test/path"));
    assert_eq!(abs("test/path/."), cwd.join("test/path"));
}

#[cfg(windows)]
#[test]
fn eliminate_current_dir_backslashes() {
    let cwd = current().path().clone();
    assert_eq!(abs(r#".\"#), cwd);
    assert_eq!(abs(r".\test"), cwd.join("test"));
    assert_eq!(abs(r".\test\.\path"), cwd.join(r"test\path"));
    assert_eq!(abs(r"test\path\."), cwd.join(r"test\path"));
}

#[test]
fn eliminate_parent_dir() {
    let cwd = current();
    let cwd_path = cwd.path();
    let parent = path::clean(cwd.parent().unwrap().path());
    let grandparent = path::clean(cwd.parent().unwrap().parent().unwrap().path());

    assert_eq!(abs("test/.."), cwd_path.clone());
    assert_eq!(abs("test/path/.."), cwd_path.join("test"));
    assert_eq!(abs("test/../path"), cwd_path.join("path"));
    assert_eq!(abs("test/path/../../"), cwd_path.clone());
    assert_eq!(abs("test/path/../../.."), parent.clone());
    assert_eq!(abs("test/path/../../../.."), grandparent);
    assert_eq!(
        abs("test/path/../../another/path"),
        cwd_path.join("another/path")
    );
    assert_eq!(
        abs("test/path/../../another/path/.."),
        cwd_path.join("another")
    );
    assert_eq!(abs("../test"), parent.join("test"));
    assert_eq!(abs("../test/"), parent.join("test"));
    assert_eq!(abs("../test/path"), parent.join("test/path"));
    assert_eq!(abs("../test/.."), parent);
}

#[cfg(windows)]
#[test]
fn eliminate_parent_dir_backslashes() {
    let cwd = current();
    let cwd_path = cwd.path();
    let parent = path::clean(cwd.parent().unwrap().path());
    let grandparent = path::clean(cwd.parent().unwrap().parent().unwrap().path());

    assert_eq!(abs(r"test\.."), cwd_path.clone());
    assert_eq!(abs(r"test\path\.."), cwd_path.join("test"));
    assert_eq!(abs(r"test\..\path"), cwd_path.join("path"));
    assert_eq!(abs(r#"test\path\..\..\"#), cwd_path.clone());
    assert_eq!(abs(r"test\path\..\..\.."), parent.clone());
    assert_eq!(abs(r"test\path\..\..\..\.."), grandparent);
    assert_eq!(
        abs(r"test\path\..\..\another\path"),
        cwd_path.join(r"another\path")
    );
    assert_eq!(
        abs(r"test\path\..\..\another\path\.."),
        cwd_path.join("another")
    );
    assert_eq!(abs(r"..\test"), parent.join("test"));
    assert_eq!(abs(r#"..\test\"#), parent.join("test"));
    assert_eq!(abs(r"..\test\path"), parent.join(r"test\path"));
    assert_eq!(abs(r"..\test\.."), parent);
}

#[cfg(unix)]
#[test]
fn unix_rooted_abs_paths() {
    let cases = [
        ("/", "/"),
        ("//", "/"),
        ("///", "/"),
        ("//..", "/"),
        ("/..//", "/"),
        ("/.//./", "/"),
        ("/path//to///thing", "/path/to/thing"),
        ("/./", "/"),
        ("/test/./path/", "/test/path"),
        ("/..", "/"),
        ("/../test", "/test"),
        ("/test/../path", "/path"),
        ("/test/path/../../..", "/"),
        ("/test/path/../../../..", "/"),
    ];
    for (input, expected) in cases {
        assert_eq!(abs(input), PathBuf::from(expected));
    }
}

#[cfg(windows)]
#[test]
fn windows_rooted_abs_paths() {
    let root = host_root();
    let root_str = root.to_string_lossy();
    let cases = [
        (format!(r"{root_str}\\"), root.clone()),
        (format!(r#"{root_str}.\\.\"#), root.clone()),
        (
            format!(r"{root_str}path\\to\.\thing\..\file"),
            root.join("path").join("to").join("file"),
        ),
        (format!(r"{root_str}..\\..\path"), root.join("path")),
    ];
    for (input, expected) in cases {
        assert_eq!(abs(input), expected);
    }
}

// `C:foo` isn't absolute, and `Path::join` ignores cwd for it.
#[cfg(windows)]
#[test]
fn windows_drive_relative_is_not_absolute() {
    let cwd = current().path().to_string_lossy().into_owned();
    let drive: String = cwd.chars().take(2).collect();
    assert_eq!(
        drive.chars().nth(1),
        Some(':'),
        "expected a disk cwd, got {cwd}"
    );
    let drive_rel = format!("{drive}foo");

    assert!(
        !Path::new(&drive_rel).is_absolute(),
        "{drive_rel} must not be absolute"
    );
    assert_eq!(abs(&drive_rel), PathBuf::from(&drive_rel));
    assert_ne!(abs(&drive_rel), host_root().join("foo"));
}

// `\foo` has no drive, so joining it onto cwd keeps the drive and replaces the rest.
#[cfg(windows)]
#[test]
fn windows_current_drive_root_joins_the_cwd_prefix() {
    assert!(!Path::new(r"\foo").is_absolute());
    assert_eq!(abs(r"\foo"), host_root().join("foo"));
    assert_eq!(abs(r"\foo\.\bar"), host_root().join("foo").join("bar"));
}

#[cfg(windows)]
#[test]
fn windows_unc_is_absolute() {
    let unc = PathBuf::from(r"\\server\share\a\b");
    assert!(unc.is_absolute());
    assert_eq!(abs(&unc), PathBuf::from(r"\\server\share\a\b"));
}

#[cfg(windows)]
#[test]
fn windows_verbatim_disk_is_absolute() {
    let verbatim = PathBuf::from(r"\\?\C:\foo\bar");
    assert!(verbatim.is_absolute());
    assert_eq!(abs(&verbatim), PathBuf::from(r"\\?\C:\foo\bar"));
}

fn abs(input: impl AsRef<Path>) -> PathBuf {
    filesys::Dir::new(input.as_ref()).abs_path().unwrap()
}

fn host_root() -> PathBuf {
    current().path().ancestors().last().unwrap().to_path_buf()
}

fn current() -> filesys::Dir {
    dirs::current().unwrap()
}
