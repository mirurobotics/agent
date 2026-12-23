// internal crates
use super::*;

#[tokio::test]
async fn copies_bytes_to_new_destination() {
    let dir = test_dirs::temp("testing").unwrap();
    let src = dir.file("src-file");
    files::write_string(&src, "hello world", WriteOptions::default())
        .await
        .unwrap();
    let dest = dir.file("dest-file");

    files::copy_to(&src, &dest, Overwrite::Deny).await.unwrap();

    assert!(src.exists(), "source should still exist after copy");
    assert!(dest.exists(), "destination should exist after copy");
    assert_eq!(files::read_string(&dest).await.unwrap(), "hello world");
    assert_eq!(files::read_string(&src).await.unwrap(), "hello world");
}

#[tokio::test]
async fn same_path_existing_file_succeeds() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");
    files::write_string(&file, "content", WriteOptions::default())
        .await
        .unwrap();

    files::copy_to(&file, &file, Overwrite::Deny).await.unwrap();
    assert!(file.exists());
    assert_eq!(files::read_string(&file).await.unwrap(), "content");
}

#[tokio::test]
async fn same_path_missing_file_returns_path_does_not_exist() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("nonexistent");

    assert!(matches!(
        files::copy_to(&file, &file, Overwrite::Deny)
            .await
            .unwrap_err(),
        FileSysErr::PathDoesNotExistErr { .. }
    ));
}

#[tokio::test]
async fn overwrite_deny_existing_dest_is_invalid_overwrite() {
    let dir = test_dirs::temp("testing").unwrap();
    let src = dir.file("src-file");
    files::write_string(&src, "src", WriteOptions::default())
        .await
        .unwrap();
    let dest = dir.file("dest-file");
    files::write_string(&dest, "dest", WriteOptions::default())
        .await
        .unwrap();

    assert!(matches!(
        files::copy_to(&src, &dest, Overwrite::Deny)
            .await
            .unwrap_err(),
        FileSysErr::InvalidFileOverwriteErr { .. }
    ));
    assert_eq!(
        files::read_string(&dest).await.unwrap(),
        "dest",
        "a refused copy should leave the destination unchanged"
    );
}

#[tokio::test]
async fn overwrite_allow_with_existing_dest_overwrites() {
    let dir = test_dirs::temp("testing").unwrap();
    let src = dir.file("src-file");
    files::write_string(&src, "new", WriteOptions::default())
        .await
        .unwrap();
    let dest = dir.file("dest-file");
    files::write_string(&dest, "old", WriteOptions::default())
        .await
        .unwrap();

    files::copy_to(&src, &dest, Overwrite::Allow).await.unwrap();
    assert_eq!(files::read_string(&dest).await.unwrap(), "new");
    assert_eq!(files::read_string(&src).await.unwrap(), "new");
}

#[tokio::test]
async fn source_missing_returns_path_does_not_exist() {
    let dir = test_dirs::temp("testing").unwrap();
    let src = dir.file("nonexistent-src");
    let dest = dir.file("dest");

    assert!(matches!(
        files::copy_to(&src, &dest, Overwrite::Allow)
            .await
            .unwrap_err(),
        FileSysErr::PathDoesNotExistErr { .. }
    ));
}

#[tokio::test]
async fn creates_parent_dirs_for_destination() {
    let dir = test_dirs::temp("testing").unwrap();
    let src = dir.file("src-file");
    files::write_string(&src, "nested", WriteOptions::default())
        .await
        .unwrap();
    let dest_dir = dir.subdir("a").subdir("b").subdir("c");
    let dest = dest_dir.file("dest-file");

    assert!(!dest_dir.exists());
    files::copy_to(&src, &dest, Overwrite::Deny).await.unwrap();
    assert!(dest.exists());
    assert_eq!(files::read_string(&dest).await.unwrap(), "nested");
}

#[tokio::test]
async fn copy_readonly_source() {
    let dir = test_dirs::temp("testing").unwrap();
    let src = dir.file("src-file");
    files::write_string(&src, "synced", WriteOptions::default())
        .await
        .unwrap();
    let dest = dir.file("dest-file");

    let original_permissions = files::permissions(&src).await.unwrap();
    let mut readonly_permissions = original_permissions.clone();
    readonly_permissions.set_readonly(true);
    files::set_permissions(&src, readonly_permissions)
        .await
        .unwrap();

    let result = files::copy_to(&src, &dest, Overwrite::Deny).await;
    let dest_contents = files::read_string(&dest).await;
    let dest_permissions = files::permissions(&dest).await;

    files::set_permissions(&src, original_permissions.clone())
        .await
        .unwrap();
    if dest.exists() {
        files::set_permissions(&dest, original_permissions)
            .await
            .unwrap();
    }

    result.unwrap();
    assert_eq!(dest_contents.unwrap(), "synced");
    assert!(dest_permissions.unwrap().readonly());
}

#[tokio::test]
async fn unreadable_source_returns_permission_denied() {
    let dir = test_dirs::temp("testing").unwrap();
    let src = dir.file("src-file");
    files::write_string(&src, "secret", WriteOptions::default())
        .await
        .unwrap();
    let unreadable = make_unreadable(&src);
    let dest = dir.file("dest-file");

    let err = files::copy_to(&src, &dest, Overwrite::Deny)
        .await
        .unwrap_err();

    assert!(matches!(err, FileSysErr::CopyFileErr(_)), "got {err:?}");
    let FileSysErr::CopyFileErr(err) = err else {
        panic!("expected CopyFileErr");
    };
    assert_eq!(err.source.kind(), std::io::ErrorKind::PermissionDenied);
    assert!(!dest.exists(), "destination should not be created");

    drop(unreadable);
    files::copy_to(&src, &dest, Overwrite::Deny).await.unwrap();
    assert_eq!(files::read_string(&dest).await.unwrap(), "secret");
}

#[tokio::test]
async fn directory_source_errs_without_overwriting_dest() {
    let dir = test_dirs::temp("testing").unwrap();
    let src = filesys::File::new(dir.path().clone());
    let dest = dir.file("dest-file");
    files::write_string(&dest, "keep", WriteOptions::default())
        .await
        .unwrap();

    let err = files::copy_to(&src, &dest, Overwrite::Allow)
        .await
        .unwrap_err();

    assert!(matches!(err, FileSysErr::CopyFileErr(_)), "got {err:?}");
    assert_eq!(files::read_string(&dest).await.unwrap(), "keep");
}

#[tokio::test]
async fn directory_source_errs_without_creating_dest() {
    let dir = test_dirs::temp("testing").unwrap();
    let src = filesys::File::new(dir.path().clone());
    let dest = dir.file("dest-file");

    let err = files::copy_to(&src, &dest, Overwrite::Deny)
        .await
        .unwrap_err();

    assert!(matches!(err, FileSysErr::CopyFileErr(_)), "got {err:?}");
    assert!(!dest.exists(), "destination should not be created");
}
