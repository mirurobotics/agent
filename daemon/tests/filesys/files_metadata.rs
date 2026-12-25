// internal crates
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

#[cfg(unix)]
#[tokio::test]
async fn parent_is_a_file() {
    let dir = test_dirs::temp("testing").unwrap();
    let parent = dir.subdir("test-file");
    test_dirs::block_with_file(&parent).await;

    let result = files::metadata(&parent.file("child")).await;

    assert!(matches!(result, Err(FileSysErr::FileMetadataErr(_))));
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
    assert!(metadata.modified().unwrap().elapsed().unwrap() < std::time::Duration::from_secs(1));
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
    async fn parent_is_a_file() {
        let dir = test_dirs::temp("testing").unwrap();
        let parent = dir.subdir("test-file");
        test_dirs::block_with_file(&parent).await;
        let permissions = std::fs::metadata(dir.path()).unwrap().permissions();

        let result = files::set_permissions(&parent.file("child"), permissions).await;

        assert!(matches!(result, Err(FileSysErr::WriteFileErr(_))));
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
