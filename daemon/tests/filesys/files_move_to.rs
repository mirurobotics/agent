// internal crates
use super::*;

#[tokio::test]
async fn src_doesnt_exist() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");

    assert!(matches!(
        files::move_to(&file, &file, Overwrite::Deny)
            .await
            .unwrap_err(),
        FileSysErr::PathDoesNotExistErr { .. }
    ));

    assert!(matches!(
        files::move_to(&file, &file, Overwrite::Allow)
            .await
            .unwrap_err(),
        FileSysErr::PathDoesNotExistErr { .. }
    ));
}

#[tokio::test]
async fn dest_doesnt_exist() {
    let dir = test_dirs::temp("testing").unwrap();
    let src = dir.file("src-file");
    files::write_string(&src, "test", WriteOptions::default())
        .await
        .unwrap();
    let dest = dir.file("dest-file");

    assert!(src.exists());
    assert!(!dest.exists());
    files::move_to(&src, &dest, Overwrite::Deny).await.unwrap();
    assert!(dest.exists());
    assert!(!src.exists());

    let tmp = src;
    let src = dest;
    let dest = tmp;
    assert!(src.exists());
    assert!(!dest.exists());
    files::move_to(&src, &dest, Overwrite::Allow).await.unwrap();
    assert!(dest.exists());
    assert!(!src.exists());
}

#[tokio::test]
async fn dest_exists_overwrite_false() {
    let dir = test_dirs::temp("testing").unwrap();
    let src = dir.file("src-file");
    files::write_string(&src, "src", WriteOptions::default())
        .await
        .unwrap();
    let dest = dir.file("dest-file");
    files::write_string(&dest, "dest", WriteOptions::default())
        .await
        .unwrap();

    assert!(src.exists());
    assert!(dest.exists());
    assert!(matches!(
        files::move_to(&src, &dest, Overwrite::Deny)
            .await
            .unwrap_err(),
        FileSysErr::InvalidFileOverwriteErr { .. }
    ));
}

#[tokio::test]
async fn dest_exists_overwrite_true() {
    let dir = test_dirs::temp("testing").unwrap();
    let src = dir.file("src-file");
    files::write_string(&src, "src", WriteOptions::default())
        .await
        .unwrap();
    let dest = dir.file("dest-file");
    files::write_string(&dest, "dest", WriteOptions::default())
        .await
        .unwrap();

    assert!(src.exists());
    assert!(dest.exists());
    files::move_to(&src, &dest, Overwrite::Allow).await.unwrap();
    assert!(dest.exists());
    assert!(!src.exists());
}

#[tokio::test]
async fn src_and_dest_are_same_file() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");
    files::write_string(&file, "test", WriteOptions::default())
        .await
        .unwrap();
    files::move_to(&file, &file, Overwrite::Deny).await.unwrap();
    file.assert_exists().unwrap();
    files::move_to(&file, &file, Overwrite::Allow)
        .await
        .unwrap();
    assert!(file.exists());
    assert!(files::read_string(&file).await.unwrap() == "test");
}
