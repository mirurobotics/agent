// standard crates
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::{collections::HashSet, env, path::PathBuf};

// internal crates
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::filesys::{self, dirs, files, FileSysErr, PathExt, WriteOptions};

// external crates
#[allow(unused_imports)]
use tracing::{debug, error, info, trace, warn};

pub mod assert_exists {
    use super::*;

    #[tokio::test]
    async fn success() {
        let dir = test_dirs::temp("testing").unwrap();
        dir.assert_exists().unwrap();
    }

    #[test]
    fn failure() {
        let dir = filesys::Dir::new(PathBuf::from("nonexistent").join("path"));
        assert!(matches!(
            dir.assert_exists().unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }
}

pub mod delete {
    use super::*;

    #[tokio::test]
    async fn exists() {
        let dir = test_dirs::temp("testing").unwrap();
        assert!(dir.exists());
        dirs::delete(&dir).await.unwrap();
        assert!(!dir.exists());
    }

    #[tokio::test]
    async fn doesnt_exist() {
        let dir = filesys::Dir::new(PathBuf::from("doesnt_exist"));
        assert!(!dir.exists());
        dirs::delete(&dir).await.unwrap();
        assert!(!dir.exists());
    }
}

pub mod delete_files_except {
    use super::*;

    #[tokio::test]
    async fn deletes_only_the_files_not_kept() {
        let tmp = test_dirs::temp("testing").unwrap();
        let dir = tmp.to_dir();
        let kept = dir.file("kept");
        let other = dir.file("other");
        for file in [&kept, &other] {
            files::write_string(file, "x", WriteOptions::OVERWRITE_ATOMIC)
                .await
                .unwrap();
        }

        let kept_names = HashSet::from(["kept".to_string()]);
        dirs::delete_files_except(&dir, &kept_names).await;

        assert!(kept.exists());
        assert!(!other.exists());
    }

    #[tokio::test]
    async fn a_missing_dir_is_not_created() {
        let tmp = test_dirs::temp("testing").unwrap();
        let dir = tmp.to_dir().subdir("missing");

        dirs::delete_files_except(&dir, &HashSet::new()).await;

        assert!(!dir.exists());
    }
}

pub mod new_home_dir {
    use super::*;

    #[test]
    fn success() {
        let dir = dirs::home().unwrap();

        assert!(dir.exists());
        assert!(dir.path().is_absolute());
        assert_eq!(dir.path(), &std::env::home_dir().unwrap());
    }
}

pub mod new_current_dir {
    use super::*;

    #[test]
    fn success() {
        let dir = dirs::current().unwrap();
        assert!(dir.exists());
        assert_eq!(dir.path(), &env::current_dir().unwrap());
    }
}

pub mod create_temp_dir {
    use super::*;

    #[tokio::test]
    async fn success() {
        let dir = test_dirs::temp("testing").unwrap();
        assert!(dir.exists());
        assert!(dir.path().to_str().unwrap().contains("testing"));
    }
}

mod create {
    use super::*;

    mod success {
        use super::*;

        #[tokio::test]
        async fn doesnt_exist() {
            let temp_dir = test_dirs::temp("testing").unwrap();

            let subdir = temp_dir.subdir(PathBuf::from("subdir"));
            dirs::create(&subdir).await.unwrap();
            assert!(subdir.exists());
        }

        #[tokio::test]
        async fn parent_doesnt_exist() {
            let temp_dir = test_dirs::temp("testing").unwrap();

            let subdir = temp_dir.subdir(PathBuf::from("does/not/exist"));
            dirs::create(&subdir).await.unwrap();
            assert!(subdir.exists());
        }

        #[tokio::test]
        async fn already_exists() {
            let dir = test_dirs::temp("testing").unwrap();
            dirs::create(&dir).await.unwrap();
            assert!(dir.exists());
        }
    }
}

mod create_if_absent {
    use super::*;

    #[tokio::test]
    async fn doesnt_exist() {
        let temp_dir = test_dirs::temp("testing").unwrap();

        let subdir = temp_dir.subdir(PathBuf::from("subdir"));
        dirs::create_if_absent(&subdir).await.unwrap();
        assert!(subdir.exists());
    }

    #[tokio::test]
    async fn exists() {
        let dir = test_dirs::temp("testing").unwrap();

        let file = dir.file("test-file");
        files::write_string(&file, "arglebargle", WriteOptions::default())
            .await
            .unwrap();

        dirs::create_if_absent(&dir).await.unwrap();
        assert!(dir.exists());
        assert!(file.exists());
    }
}

mod subdirs {
    use super::*;

    #[tokio::test]
    async fn empty() {
        let dir = test_dirs::temp("testing").unwrap();
        assert_eq!(dirs::subdirs(&dir).await.unwrap().len(), 0);
    }

    #[tokio::test]
    async fn success() {
        let dir = test_dirs::temp("testing").unwrap();

        let subdir1 = dir.subdir(PathBuf::from("subdir1"));
        dirs::create(&subdir1).await.unwrap();
        let subdir2 = dir.subdir(PathBuf::from("subdir2"));
        dirs::create(&subdir2).await.unwrap();
        assert!(subdir1.exists());
        assert!(subdir2.exists());

        let subdirs = dirs::subdirs(&dir).await.unwrap();
        assert_eq!(subdirs.len(), 2);
        assert!(subdirs.iter().any(|subdir| subdir.path() == subdir1.path()));
        assert!(subdirs.iter().any(|subdir| subdir.path() == subdir2.path()));
    }
}

mod list_files {
    use super::*;

    #[tokio::test]
    async fn empty() {
        let dir = test_dirs::temp("testing").unwrap();
        assert_eq!(dirs::files(&dir).await.unwrap().len(), 0);
    }

    #[tokio::test]
    async fn success() {
        let dir = test_dirs::temp("testing").unwrap();

        let file1 = dir.file("file1.txt");
        files::write_string(&file1, "arglebargle", WriteOptions::default())
            .await
            .unwrap();
        let file2 = dir.file("file2.txt");
        files::write_string(&file2, "arglebargle", WriteOptions::default())
            .await
            .unwrap();

        let files = dirs::files(&dir).await.unwrap();
        assert_eq!(files.len(), 2);
        assert!(files.iter().any(|file| file.path() == file1.path()));
        assert!(files.iter().any(|file| file.path() == file2.path()));
    }
}

mod is_empty {
    use super::*;

    #[tokio::test]
    async fn success() {
        let dir = test_dirs::temp("testing").unwrap();
        assert!(dirs::is_empty(&dir).await.unwrap());
    }

    #[tokio::test]
    async fn has_files() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test");
        files::write_string(&file, "arglechargle", WriteOptions::default())
            .await
            .unwrap();
        assert!(!dirs::is_empty(&dir).await.unwrap());
    }

    #[tokio::test]
    async fn has_subdirs() {
        let dir = test_dirs::temp("testing").unwrap();
        let subdir = dir.subdir(PathBuf::from("test"));
        dirs::create(&subdir).await.unwrap();
        assert!(!dirs::is_empty(&dir).await.unwrap());
    }
}

#[path = "dirs_delete_if_empty_recursive.rs"]
mod delete_if_empty_recursive;

pub mod set_permissions {
    use super::*;

    #[tokio::test]
    async fn doesnt_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let target = dir.subdir("nonexistent-dir");
        let permissions = std::fs::metadata(dir.path()).unwrap().permissions();

        assert!(matches!(
            dirs::set_permissions(&target, permissions)
                .await
                .unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn basic_permissions() {
        let dir = test_dirs::temp("testing").unwrap();
        let target = dir.subdir("test-dir");
        dirs::create(&target).await.unwrap();

        let readonly = std::fs::Permissions::from_mode(0o555);
        let readwrite = std::fs::Permissions::from_mode(0o755);
        let restricted = std::fs::Permissions::from_mode(0o700);

        dirs::set_permissions(&target, readonly).await.unwrap();
        let perms = dirs::permissions(&target).await.unwrap();
        assert_eq!(perms.mode() & 0o777, 0o555);

        dirs::set_permissions(&target, readwrite).await.unwrap();
        let perms = dirs::permissions(&target).await.unwrap();
        assert_eq!(perms.mode() & 0o777, 0o755);

        dirs::set_permissions(&target, restricted).await.unwrap();
        let perms = dirs::permissions(&target).await.unwrap();
        assert_eq!(perms.mode() & 0o777, 0o700);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn all_permission_combinations() {
        let dir = test_dirs::temp("testing").unwrap();
        let target = dir.subdir("test-dir");
        dirs::create(&target).await.unwrap();

        let permissions = [0o500, 0o700, 0o550, 0o555, 0o755, 0o777];

        for mode in permissions {
            let expected = std::fs::Permissions::from_mode(mode);
            dirs::set_permissions(&target, expected.clone())
                .await
                .unwrap();
            let actual = dirs::permissions(&target).await.unwrap();
            assert_eq!(actual.mode() & 0o777, expected.mode() & 0o777);
        }
    }
}

pub mod permissions {
    use super::*;

    #[tokio::test]
    async fn doesnt_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let target = dir.subdir("nonexistent-dir");

        assert!(matches!(
            dirs::permissions(&target).await.unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn returns_current_permissions() {
        let dir = test_dirs::temp("testing").unwrap();
        let target = dir.subdir("test-dir");
        dirs::create(&target).await.unwrap();

        dirs::set_permissions(&target, std::fs::Permissions::from_mode(0o750))
            .await
            .unwrap();
        let perms = dirs::permissions(&target).await.unwrap();
        assert_eq!(perms.mode() & 0o777, 0o750);
    }
}
