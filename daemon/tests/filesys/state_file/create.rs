// internal crates
use super::*;

#[tokio::test]
async fn doesnt_exist_overwrite_false() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");

    let state_file = TokenFile::create(file, &Token::default(), Overwrite::Deny)
        .await
        .unwrap();
    assert_eq!(state_file.read().as_ref(), &Token::default());
}

#[tokio::test]
async fn doesnt_exist_overwrite_true() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");

    let state_file = TokenFile::create(file, &Token::default(), Overwrite::Allow)
        .await
        .unwrap();
    assert_eq!(state_file.read().as_ref(), &Token::default());
}

#[tokio::test]
async fn exists_overwrite_false() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");

    files::write_string(&file, "invalid-data", WriteOptions::default())
        .await
        .unwrap();

    let result = TokenFile::create(file, &Token::default(), Overwrite::Deny).await;
    assert!(matches!(
        result,
        Err(FileSysErr::InvalidFileOverwriteErr(_))
    ));
}

#[tokio::test]
async fn exists_overwrite_true() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");

    files::write_string(&file, "invalid-data", WriteOptions::default())
        .await
        .unwrap();

    let state_file = TokenFile::create(file, &Token::default(), Overwrite::Allow)
        .await
        .unwrap();
    assert_eq!(state_file.read().as_ref(), &Token::default());
}
