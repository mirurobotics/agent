// standard crates
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

// internal crates
use super::*;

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
    async fn parent_is_a_file() {
        let dir = test_dirs::temp("testing").unwrap();
        let parent = dir.subdir("test-file");
        test_dirs::block_with_file(&parent).await;
        let permissions = std::fs::metadata(dir.path()).unwrap().permissions();

        let result = dirs::set_permissions(&parent.subdir("child"), permissions).await;

        assert!(matches!(result, Err(FileSysErr::SetDirPermissionsErr(_))));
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

pub mod get_permissions {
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
    async fn parent_is_a_file() {
        let dir = test_dirs::temp("testing").unwrap();
        let parent = dir.subdir("test-file");
        test_dirs::block_with_file(&parent).await;

        let result = dirs::permissions(&parent.subdir("child")).await;

        assert!(matches!(result, Err(FileSysErr::DirMetadataErr(_))));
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
