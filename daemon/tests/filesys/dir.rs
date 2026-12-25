// standard crates
#[cfg(unix)]
use std::ffi::OsStr;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::{env, path::PathBuf};

// internal crates
use miru_daemon::filesys::{self, FileSysErr, PathExt};

// external crates
#[allow(unused_imports)]
use tracing::{debug, error, info, trace, warn};

pub mod display {
    use super::*;

    #[test]
    fn absolute_path() {
        let tmp = crate::test_utils::filesys::dirs::temp("dir-display").unwrap();
        let dir = tmp.subdir("test-dir");
        assert_eq!(dir.path(), &tmp.path().join("test-dir"));
    }

    #[test]
    fn relative_path() {
        let dir = filesys::Dir::new(PathBuf::from("relative").join("dir"));
        assert_eq!(dir.path(), &PathBuf::from("relative").join("dir"));
    }
}

pub mod new_normalization {
    use super::*;

    #[test]
    fn strips_dot_component() {
        assert_eq!(
            filesys::Dir::new(PathBuf::from("a").join(".").join("b"))
                .path()
                .as_os_str(),
            PathBuf::from("a").join("b").as_os_str(),
        );
    }

    #[test]
    fn strips_trailing_separator() {
        assert_eq!(
            filesys::Dir::new(PathBuf::from("a").join("b").join(""))
                .path()
                .as_os_str(),
            PathBuf::from("a").join("b").as_os_str(),
        );
    }

    #[test]
    fn preserves_parent_dir_component() {
        assert_eq!(
            filesys::Dir::new(PathBuf::from("a").join("..").join("b"))
                .path()
                .as_os_str(),
            PathBuf::from("a").join("..").join("b").as_os_str(),
        );
    }
}

pub mod name {
    use super::*;

    pub mod success {
        use super::*;

        #[test]
        fn basic_names() {
            let dir = filesys::Dir::new(PathBuf::from("lebron").join("james"));
            assert_eq!(dir.name().unwrap(), "james");

            let dir = filesys::Dir::new(PathBuf::from("lebron").join("james").join(""));
            assert_eq!(dir.name().unwrap(), "james");
        }

        #[test]
        fn with_special_characters() {
            let dir = filesys::Dir::new(PathBuf::from("path").join("my-dir_123"));
            assert_eq!(dir.name().unwrap(), "my-dir_123");

            let dir = filesys::Dir::new(PathBuf::from("path").join("dir.with.dots"));
            assert_eq!(dir.name().unwrap(), "dir.with.dots");

            let dir = filesys::Dir::new(PathBuf::from("path").join("dir with spaces"));
            assert_eq!(dir.name().unwrap(), "dir with spaces");
        }

        #[test]
        fn with_unicode() {
            let dir = filesys::Dir::new(PathBuf::from("path").join("目录"));
            assert_eq!(dir.name().unwrap(), "目录");

            let dir = filesys::Dir::new(PathBuf::from("path").join("привет"));
            assert_eq!(dir.name().unwrap(), "привет");

            let dir = filesys::Dir::new(PathBuf::from("path").join("🦀"));
            assert_eq!(dir.name().unwrap(), "🦀");
        }
    }

    pub mod failure {
        use super::*;

        #[test]
        fn root_directory() {
            let dir = filesys::Dir::new("/");
            assert!(matches!(
                dir.name().unwrap_err(),
                FileSysErr::UnknownDirNameErr { .. }
            ));
        }

        #[test]
        fn empty_path() {
            let dir = filesys::Dir::new("");
            assert!(matches!(
                dir.name().unwrap_err(),
                FileSysErr::UnknownDirNameErr { .. }
            ));
        }

        #[cfg(unix)]
        #[test]
        fn non_utf8_name() {
            let dir = filesys::Dir::new(OsStr::from_bytes(b"/data/\xff"));
            assert!(matches!(
                dir.name().unwrap_err(),
                FileSysErr::UnknownDirNameErr { .. }
            ));
        }
    }
}

pub mod parent {
    use super::*;

    pub mod success {
        use super::*;

        #[test]
        fn simple() {
            let dir = filesys::Dir::new(PathBuf::from("path").join("dir"));
            assert_eq!(dir.parent().unwrap().name().unwrap(), "path");
        }

        #[test]
        fn with_trailing_separator() {
            let dir = filesys::Dir::new(PathBuf::from("path").join("dir").join(""));
            assert_eq!(dir.parent().unwrap().name().unwrap(), "path");
        }

        #[test]
        fn with_trailing_separator_and_dot() {
            let dir = filesys::Dir::new(PathBuf::from("path").join("dir").join("."));
            assert_eq!(dir.parent().unwrap().name().unwrap(), "path");
        }

        #[test]
        fn with_trailing_separator_and_dot_dot() {
            let dir =
                filesys::Dir::new(PathBuf::from("bronny").join("james").join("jr").join(".."));
            assert_eq!(dir.parent().unwrap().name().unwrap(), "bronny");
        }

        #[test]
        fn empty_path() {
            let dir = filesys::Dir::new("");

            let current_dir_path = env::current_dir().unwrap();
            let expected = current_dir_path.parent().unwrap();
            assert_eq!(dir.parent().unwrap().path(), expected);
        }
    }

    pub mod failure {
        use super::*;

        #[test]
        fn root_directory() {
            let dir = filesys::Dir::new("/");
            assert!(matches!(
                dir.parent().unwrap_err(),
                FileSysErr::UnknownParentDirForDirErr { .. }
            ));
        }
    }
}

pub mod valid_dir_name {
    use super::*;

    pub mod success {
        use super::*;

        #[test]
        fn basic() {
            let dir_name = "is_valid_dir_name";
            assert!(filesys::Dir::is_valid_dir_name(dir_name));
            filesys::Dir::assert_valid_dir_name(dir_name).unwrap();
        }

        #[test]
        fn exact_max_length() {
            let dir_name = "a".repeat(255);
            assert!(filesys::Dir::is_valid_dir_name(&dir_name));
            filesys::Dir::assert_valid_dir_name(&dir_name).unwrap();
        }

        #[test]
        fn contains_special_characters() {
            let special_chars = "!@#$%^&*()";
            for special_char in special_chars.chars() {
                let dir_name = format!("is_valid_dir_name{special_char}");
                assert!(filesys::Dir::is_valid_dir_name(&dir_name));
                filesys::Dir::assert_valid_dir_name(&dir_name).unwrap();
            }
        }

        #[test]
        fn contains_leading_trailing_spaces() {
            let dir_name = "  is_valid_dir_name  ";
            assert!(filesys::Dir::is_valid_dir_name(dir_name));
            filesys::Dir::assert_valid_dir_name(dir_name).unwrap();
        }
    }

    pub mod failure {
        use super::*;

        #[test]
        fn empty_string() {
            let dir_name = "";
            assert!(!filesys::Dir::is_valid_dir_name(dir_name));
            assert!(matches!(
                filesys::Dir::assert_valid_dir_name(dir_name).unwrap_err(),
                FileSysErr::InvalidDirNameErr { .. }
            ));
        }

        #[test]
        fn contains_slash() {
            let dir_name = "invalid/dir_name";
            assert!(!filesys::Dir::is_valid_dir_name(dir_name));
            assert!(matches!(
                filesys::Dir::assert_valid_dir_name(dir_name).unwrap_err(),
                FileSysErr::InvalidDirNameErr { .. }
            ));
        }

        #[test]
        fn contains_null_byte() {
            let dir_name = "invalid\0dir_name";
            assert!(!filesys::Dir::is_valid_dir_name(dir_name));
            assert!(matches!(
                filesys::Dir::assert_valid_dir_name(dir_name).unwrap_err(),
                FileSysErr::InvalidDirNameErr { .. }
            ));
        }

        #[test]
        fn exceeds_max_length() {
            let dir_name = "a".repeat(256);
            assert!(!filesys::Dir::is_valid_dir_name(&dir_name));
            assert!(matches!(
                filesys::Dir::assert_valid_dir_name(&dir_name).unwrap_err(),
                FileSysErr::InvalidDirNameErr { .. }
            ));
        }
    }
}

#[path = "dir_children.rs"]
mod children;
