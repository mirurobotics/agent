// standard crates
use std::path::{Path, PathBuf};

// internal crates
use crate::test_utils::filesys::{dirs as test_dirs, files as test_files};
use miru_daemon::filesys::{
    self, dirs, path, Atomic, FileSysErr, Overwrite, PathExt, WriteOptions,
};

pub mod exists {
    use super::*;

    #[tokio::test]
    async fn existing_path() {
        let dir = test_dirs::temp("testing").unwrap();
        assert!(dir.exists());
    }

    #[test]
    fn nonexistent_path() {
        let dir = filesys::Dir::new(PathBuf::from("nonexistent").join("path").join("abc123"));
        assert!(!dir.exists());
    }
}

pub mod try_exists {
    use super::*;

    #[tokio::test]
    async fn returns_true_for_existing_file() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.to_dir().file("present.txt");
        test_files::seed(&file, "contents").await;

        assert!(file.try_exists().unwrap());
    }

    #[tokio::test]
    async fn returns_false_for_missing_file_in_existing_dir() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.to_dir().file("absent.txt");

        assert!(!file.try_exists().unwrap());
    }

    #[tokio::test]
    async fn returns_false_when_parent_dir_does_not_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.to_dir().subdir("nope").file("absent.txt");

        assert!(!file.try_exists().unwrap());
    }

    #[test]
    fn returns_err_when_path_is_invalid() {
        let result = filesys::File::new("invalid\0path").try_exists();
        assert!(
            matches!(result, Err(FileSysErr::PathExistenceErr(_))),
            "expected PathExistenceErr, got {result:?}"
        );
    }
}

pub mod write_options {
    use super::*;

    #[test]
    fn default() {
        let opts = WriteOptions::default();
        assert_eq!(opts.overwrite, Overwrite::Deny);
        assert_eq!(opts.atomic, Atomic::Yes);
    }

    #[test]
    fn overwrite_atomic() {
        assert_eq!(WriteOptions::OVERWRITE_ATOMIC.overwrite, Overwrite::Allow);
        assert_eq!(WriteOptions::OVERWRITE_ATOMIC.atomic, Atomic::Yes);
    }

    #[test]
    fn overwrite() {
        assert_eq!(
            WriteOptions::OVERWRITE_NONATOMIC.overwrite,
            Overwrite::Allow
        );
        assert_eq!(WriteOptions::OVERWRITE_NONATOMIC.atomic, Atomic::No);
    }
}

#[path = "path_abs.rs"]
pub mod abs_path;

pub mod clean {
    // Relative cases from path-clean
    // (https://github.com/danreeves/path-clean). `/`-rooted literals are
    // Unix path syntax (`//` is a UNC prefix on Windows), so those tables
    // stay unix-gated.
    use super::*;

    #[test]
    fn empty_path_is_current_dir() {
        assert_eq!(cleaned(""), PathBuf::from("."));
    }

    #[test]
    fn clean_paths_dont_change() {
        for input in [".", ".."] {
            assert_eq!(cleaned(input), PathBuf::from(input));
        }
    }

    #[test]
    fn replace_multiple_slashes() {
        let cases = [
            (".//", "."),
            ("..//", ".."),
            ("././/./", "."),
            ("path//to///thing", "path/to/thing"),
        ];
        for (input, expected) in cases {
            assert_eq!(cleaned(input), PathBuf::from(expected));
        }
    }

    #[cfg(windows)]
    #[test]
    fn replace_multiple_backslashes() {
        let cases = [
            (r".\\", "."),
            (r"..\\", ".."),
            (r".\.\.\\.", "."),
            (r"path\\to\\\thing", r"path\to\thing"),
        ];
        for (input, expected) in cases {
            assert_eq!(cleaned(input), PathBuf::from(expected));
        }
    }

    #[test]
    fn eliminate_current_dir() {
        let cases = [
            ("./", "."),
            ("./test", "test"),
            ("./test/./path", "test/path"),
            ("test/path/.", "test/path"),
        ];
        for (input, expected) in cases {
            assert_eq!(cleaned(input), PathBuf::from(expected));
        }
    }

    #[cfg(windows)]
    #[test]
    fn eliminate_current_dir_backslashes() {
        let cases = [
            (r#".\"#, "."),
            (r".\test", "test"),
            (r".\test\.\path", r"test\path"),
            (r"test\path\.", r"test\path"),
        ];
        for (input, expected) in cases {
            assert_eq!(cleaned(input), PathBuf::from(expected));
        }
    }

    #[test]
    fn eliminate_parent_dir() {
        let cases = [
            ("test/..", "."),
            ("test/path/..", "test"),
            ("test/../path", "path"),
            ("test/path/../../", "."),
            ("test/path/../../..", ".."),
            ("test/path/../../../..", "../.."),
            ("test/path/../../another/path", "another/path"),
            ("test/path/../../another/path/..", "another"),
            ("../test", "../test"),
            ("../test/", "../test"),
            ("../test/path", "../test/path"),
            ("../test/..", ".."),
        ];
        for (input, expected) in cases {
            assert_eq!(cleaned(input), PathBuf::from(expected));
        }
    }

    #[cfg(windows)]
    #[test]
    fn eliminate_parent_dir_backslashes() {
        let cases = [
            (r"test\..", "."),
            (r"test\path\..", "test"),
            (r"test\..\path", "path"),
            (r#"test\path\..\..\"#, "."),
            (r"test\path\..\..\..", ".."),
            (r"test\path\..\..\..\..", r"..\.."),
            (r"test\path\..\..\another\path", r"another\path"),
            (r"test\path\..\..\another\path\..", "another"),
            (r"..\test", r"..\test"),
            (r#"..\test\"#, r"..\test"),
            (r"..\test\path", r"..\test\path"),
            (r"..\test\..", ".."),
        ];
        for (input, expected) in cases {
            assert_eq!(cleaned(input), PathBuf::from(expected));
        }
    }

    #[cfg(unix)]
    #[test]
    fn unix_rooted_paths() {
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
            assert_eq!(cleaned(input), PathBuf::from(expected));
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_unc_and_verbatim() {
        assert_eq!(
            cleaned(r"\\server\share\a\b\.."),
            PathBuf::from(r"\\server\share\a")
        );
        assert_eq!(
            cleaned(r"\\server\share\a\.\b"),
            PathBuf::from(r"\\server\share\a\b")
        );
        assert_eq!(cleaned(r"\\?\C:\foo\..\bar"), PathBuf::from(r"\\?\C:\bar"));
    }

    fn cleaned(input: &str) -> PathBuf {
        path::clean(PathBuf::from(input))
    }
}
