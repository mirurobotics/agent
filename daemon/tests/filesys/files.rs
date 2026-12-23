// standard crates
use std::future::Future;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

// internal crates
use crate::test_utils::filesys::{access::make_unreadable, dirs as test_dirs};
use miru_daemon::filesys::{self, files, Atomic, FileSysErr, Overwrite, PathExt, WriteOptions};

// external crates
use secrecy::ExposeSecret;
use serde_json::json;
#[allow(unused_imports)]
use tracing::{debug, error, info, trace, warn};

const LARGER_THAN_READ_BUFFER: usize = 20 * 1024;

pub mod assert_exists {
    use super::*;

    #[tokio::test]
    async fn success() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::write_string(&file, "test", WriteOptions::default())
            .await
            .unwrap();
        file.assert_exists().unwrap();
    }

    #[test]
    fn failure() {
        let file = filesys::File::new(PathBuf::from("nonexistent").join("path").join("file.txt"));
        assert!(matches!(
            file.assert_exists().unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }
}

pub mod delete {
    use super::*;

    #[tokio::test]
    async fn exists() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::write_string(&file, "test", WriteOptions::default())
            .await
            .unwrap();
        assert!(file.exists());
        files::delete(&file).await.unwrap();
        assert!(!file.exists());
    }

    #[tokio::test]
    async fn doesnt_exist() {
        let file = filesys::File::new(PathBuf::from("doesnt_exist"));
        assert!(!file.exists());
        files::delete(&file).await.unwrap();
        assert!(!file.exists());
    }
}

pub mod delete_or_warn {
    use super::*;

    #[tokio::test]
    async fn exists() {
        let tmp = test_dirs::temp("testing").unwrap();
        let file = tmp.to_dir().file("test-file");
        files::write_string(&file, "test", WriteOptions::default())
            .await
            .unwrap();

        files::delete_or_warn(&file).await;

        assert!(!file.exists());
    }

    #[tokio::test]
    async fn a_missing_file_is_fine() {
        let tmp = test_dirs::temp("testing").unwrap();
        let file = tmp.to_dir().file("missing");

        files::delete_or_warn(&file).await;

        assert!(!file.exists());
    }
}

#[path = "files_copy_to.rs"]
pub mod copy_to;

#[path = "files_move_to.rs"]
pub mod move_to;

pub mod read_bytes {
    use super::*;

    #[tokio::test]
    async fn read_doesnt_exist() {
        let file = filesys::File::new(PathBuf::from("doesnt_exist").join("test-file.json"));
        assert!(matches!(
            files::read_bytes(&file).await.unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }

    #[tokio::test]
    async fn read_success() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::write_string(&file, "arglebargle", WriteOptions::default())
            .await
            .unwrap();
        assert_eq!(files::read_bytes(&file).await.unwrap(), b"arglebargle");
    }
}

pub mod sha256 {
    use super::*;

    #[tokio::test]
    async fn empty_file() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("empty");
        files::write_string(&file, "", WriteOptions::default())
            .await
            .unwrap();
        assert_eq!(
            files::sha256(&file).await.unwrap(),
            "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[tokio::test]
    async fn known_vector_hello() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("hello");
        files::write_string(&file, "hello", WriteOptions::default())
            .await
            .unwrap();
        assert_eq!(
            files::sha256(&file).await.unwrap(),
            "sha256:2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
    }

    #[tokio::test]
    async fn large_file_multi_read_is_deterministic() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("large");
        let contents = "a".repeat(LARGER_THAN_READ_BUFFER);
        files::write_string(&file, &contents, WriteOptions::default())
            .await
            .unwrap();

        let first = files::sha256(&file).await.unwrap();
        let second = files::sha256(&file).await.unwrap();
        assert!(first.starts_with("sha256:"));
        assert_eq!(first, second);
    }

    #[tokio::test]
    async fn doesnt_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("nonexistent-file");
        assert!(matches!(
            files::sha256(&file).await.unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }
}

pub mod sha256_and_crc32c {
    use super::*;

    #[tokio::test]
    async fn known_vector() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("check");
        files::write_string(&file, "123456789", WriteOptions::default())
            .await
            .unwrap();

        let (digest, crc32c) = files::sha256_and_crc32c(&file).await.unwrap();
        assert_eq!(
            crc32c, 0xE306_9283,
            "CRC-32C's published check value for 123456789"
        );
        assert_eq!(digest, files::sha256(&file).await.unwrap());
    }

    #[tokio::test]
    async fn checksum_spans_multiple_reads() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("large");
        let contents = "a".repeat(LARGER_THAN_READ_BUFFER);
        files::write_string(&file, &contents, WriteOptions::default())
            .await
            .unwrap();

        let (digest, crc32c) = files::sha256_and_crc32c(&file).await.unwrap();
        assert_eq!(crc32c, 0x2228_7E53);
        assert_eq!(digest, files::sha256(&file).await.unwrap());
    }
}

pub mod read_secret_bytes {
    use super::*;

    #[tokio::test]
    async fn read_doesnt_exist() {
        let file = filesys::File::new(PathBuf::from("doesnt_exist").join("test-file.json"));
        assert!(matches!(
            files::read_secret_bytes(&file).await.unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }

    #[tokio::test]
    async fn read_success() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::write_string(&file, "arglebargle", WriteOptions::default())
            .await
            .unwrap();
        assert_eq!(
            files::read_secret_bytes(&file)
                .await
                .unwrap()
                .expose_secret(),
            b"arglebargle"
        );
    }
}

pub mod read_string {
    use super::*;

    #[tokio::test]
    async fn read_doesnt_exist() {
        let file = filesys::File::new(PathBuf::from("doesnt_exist").join("test-file.json"));
        assert!(matches!(
            files::read_string(&file).await.unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }

    #[tokio::test]
    async fn read_success() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::write_string(&file, "arglebargle", WriteOptions::default())
            .await
            .unwrap();
        assert_eq!(files::read_string(&file).await.unwrap(), "arglebargle");
    }

    #[tokio::test]
    async fn read_invalid_utf8() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::append_bytes(
            &file,
            &[0xFF, 0xFE, 0xFD],
            filesys::AppendOptions::default(),
        )
        .await
        .unwrap();
        assert!(matches!(
            files::read_string(&file).await.unwrap_err(),
            FileSysErr::ConvertUTF8Err { .. }
        ));
    }
}

pub mod read_json {
    use super::*;

    #[tokio::test]
    async fn read_doesnt_exist() {
        let file = filesys::File::new(PathBuf::from("doesnt_exist").join("test-file.json"));
        assert!(matches!(
            files::read_json::<String>(&file).await.unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }

    #[tokio::test]
    async fn read_success() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::write_string(
            &file,
            "{\"test\": \"arglebargle\"}",
            WriteOptions::default(),
        )
        .await
        .unwrap();
        assert_eq!(
            files::read_json::<serde_json::Value>(&file).await.unwrap(),
            serde_json::json!({"test": "arglebargle"})
        );
    }

    #[tokio::test]
    async fn read_invalid_json() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file.json");
        files::write_string(&file, "not valid json {{{", WriteOptions::default())
            .await
            .unwrap();
        assert!(matches!(
            files::read_json::<serde_json::Value>(&file)
                .await
                .unwrap_err(),
            FileSysErr::ParseJSONErr { .. }
        ));
    }
}

pub mod read_json_with_retry {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn missing_file_is_not_retried() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file.json");

        let start = tokio::time::Instant::now();
        let err = files::read_json_with_retry::<serde_json::Value>(&file)
            .await
            .unwrap_err();

        assert!(matches!(err, FileSysErr::PathDoesNotExistErr { .. }));
        assert_eq!(start.elapsed(), std::time::Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn unparseable_file_is_not_retried() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file.json");
        files::write_string(&file, "not valid json {{{", WriteOptions::default())
            .await
            .unwrap();

        let start = tokio::time::Instant::now();
        let err = files::read_json_with_retry::<serde_json::Value>(&file)
            .await
            .unwrap_err();

        assert!(matches!(err, FileSysErr::ParseJSONErr { .. }));
        assert_eq!(start.elapsed(), std::time::Duration::ZERO);
    }

    // a directory at the path fails every read, so each delay is waited out
    #[tokio::test(start_paused = true)]
    async fn lasting_error_is_retried_after_each_delay() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file.json");
        let blocker = filesys::Dir::new(file.path().clone());
        filesys::dirs::create(&blocker).await.unwrap();

        let start = tokio::time::Instant::now();
        files::read_json_with_retry::<serde_json::Value>(&file)
            .await
            .unwrap_err();

        assert_eq!(
            start.elapsed(),
            std::time::Duration::from_millis(50 + 250 + 1000)
        );
    }
}

#[path = "files_write_bytes.rs"]
pub mod write_bytes;

#[path = "files_write_string.rs"]
pub mod write_string;

#[path = "files_write_json.rs"]
mod write_json;

#[path = "files_append_bytes.rs"]
pub mod append_bytes;

pub mod set_permissions {
    use super::*;

    #[tokio::test]
    async fn doesnt_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("nonexistent-file");
        let permissions = std::fs::metadata(dir.path()).unwrap().permissions();

        assert!(matches!(
            files::set_permissions(&file, permissions)
                .await
                .unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn basic_permissions() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        files::write_string(&file, "test content", WriteOptions::default())
            .await
            .unwrap();
        let readonly = std::fs::Permissions::from_mode(0o444);
        let readwrite = std::fs::Permissions::from_mode(0o644);
        let executable = std::fs::Permissions::from_mode(0o755);

        files::set_permissions(&file, readonly).await.unwrap();
        let perms = files::permissions(&file).await.unwrap();
        assert_eq!(perms.mode() & 0o777, 0o444);

        files::set_permissions(&file, readwrite).await.unwrap();
        let perms = files::permissions(&file).await.unwrap();
        assert_eq!(perms.mode() & 0o777, 0o644);

        files::set_permissions(&file, executable).await.unwrap();
        let perms = files::permissions(&file).await.unwrap();
        assert_eq!(perms.mode() & 0o777, 0o755);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn all_permission_combinations() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::write_string(&file, "test content", WriteOptions::default())
            .await
            .unwrap();

        let permissions = [0o400, 0o200, 0o100, 0o440, 0o444, 0o666, 0o777];

        for mode in permissions {
            let expected = std::fs::Permissions::from_mode(mode);
            files::set_permissions(&file, expected.clone())
                .await
                .unwrap();
            let actual = files::permissions(&file).await.unwrap();
            assert_eq!(actual.mode() & 0o777, expected.mode() & 0o777);
        }
    }
}

pub mod glob {
    use super::*;
    use std::fs;

    #[test]
    fn matches_regular_file() {
        let tmp = test_dirs::temp("testing").unwrap();
        let path = tmp.path().join("data.txt");
        fs::write(&path, b"hello world").unwrap();

        let pattern = tmp.path().join("*.txt");
        let matches = files::glob(pattern.to_str().unwrap()).unwrap();

        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0], filesys::File::new(path));
    }

    #[test]
    fn non_matching_file_absent() {
        let tmp = test_dirs::temp("testing").unwrap();
        fs::write(tmp.path().join("data.log"), b"nope").unwrap();

        let pattern = tmp.path().join("*.txt");
        let matches = files::glob(pattern.to_str().unwrap()).unwrap();

        assert!(matches.is_empty());
    }

    #[test]
    fn directory_matched_by_pattern_skipped() {
        let tmp = test_dirs::temp("testing").unwrap();
        fs::create_dir(tmp.path().join("subdir")).unwrap();
        let file_path = tmp.path().join("file");
        fs::write(&file_path, b"x").unwrap();

        let pattern = tmp.path().join("*");
        let matches = files::glob(pattern.to_str().unwrap()).unwrap();

        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0], filesys::File::new(file_path));
    }

    #[test]
    fn invalid_glob_returns_error() {
        assert!(matches!(
            files::glob("[unclosed").unwrap_err(),
            FileSysErr::InvalidGlobErr { .. }
        ));
    }
}

pub mod validate_glob {
    use super::*;

    #[test]
    fn valid_glob_is_ok() {
        files::validate_glob("/logs/**/*.mcap").unwrap();
    }

    #[test]
    fn invalid_glob_returns_error() {
        assert!(matches!(
            files::validate_glob("/logs/[ab.log").unwrap_err(),
            FileSysErr::InvalidGlobErr { .. }
        ));
    }
}

pub mod metadata {
    use super::*;

    #[tokio::test]
    async fn doesnt_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("nonexistent-file");

        assert!(matches!(
            files::metadata(&file).await.unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }

    #[tokio::test]
    async fn success() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        let contents = "hello";
        files::write_string(&file, contents, WriteOptions::default())
            .await
            .unwrap();

        let metadata = files::metadata(&file).await.unwrap();
        assert!(metadata.is_file());
        assert!(!metadata.is_dir());
        assert_eq!(metadata.len(), contents.len() as u64);
        assert!(
            metadata.modified().unwrap().elapsed().unwrap() < std::time::Duration::from_secs(1)
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn reflects_set_permissions() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::write_string(&file, "test", WriteOptions::default())
            .await
            .unwrap();

        let readonly = std::fs::Permissions::from_mode(0o444);
        files::set_permissions(&file, readonly).await.unwrap();

        let metadata = files::metadata(&file).await.unwrap();
        assert_eq!(metadata.permissions().mode() & 0o777, 0o444);
    }
}

pub mod permissions {
    use super::*;

    #[tokio::test]
    async fn doesnt_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("nonexistent-file");

        assert!(matches!(
            files::permissions(&file).await.unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn basic_permissions() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        files::write_string(&file, "test content", WriteOptions::default())
            .await
            .unwrap();
        let readonly = std::fs::Permissions::from_mode(0o444);
        let readwrite = std::fs::Permissions::from_mode(0o644);
        let executable = std::fs::Permissions::from_mode(0o755);

        files::set_permissions(&file, readonly).await.unwrap();
        let perms = files::permissions(&file).await.unwrap();
        assert_eq!(perms.mode() & 0o777, 0o444);

        files::set_permissions(&file, readwrite).await.unwrap();
        let perms = files::permissions(&file).await.unwrap();
        assert_eq!(perms.mode() & 0o777, 0o644);

        files::set_permissions(&file, executable).await.unwrap();
        let perms = files::permissions(&file).await.unwrap();
        assert_eq!(perms.mode() & 0o777, 0o755);
    }
}

pub mod last_modified {
    use super::*;

    #[tokio::test]
    async fn doesnt_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("nonexistent-file");

        assert!(matches!(
            files::last_modified(&file).await.unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }

    #[tokio::test]
    async fn success() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::write_string(&file, "test", WriteOptions::default())
            .await
            .unwrap();
        let modified = files::last_modified(&file).await.unwrap();
        assert!(modified.elapsed().unwrap() < std::time::Duration::from_secs(1));
    }
}

pub mod size {
    use super::*;

    #[tokio::test]
    async fn doesnt_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("nonexistent-file");

        assert!(matches!(
            files::size(&file).await.unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }

    #[tokio::test]
    async fn success() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::write_string(&file, "test", WriteOptions::ATOMIC)
            .await
            .unwrap();
        assert_eq!(files::size(&file).await.unwrap(), 4);
    }
}
