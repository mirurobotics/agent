// internal crates
use super::*;

#[tokio::test]
async fn exists() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");

    let state_file = TokenFile::create(file, &Token::default(), Overwrite::Deny)
        .await
        .unwrap();
    assert_eq!(state_file.read().as_ref(), &Token::default());
}

#[tokio::test]
async fn file_deleted() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");

    let state_file = TokenFile::create(file.clone(), &Token::default(), Overwrite::Allow)
        .await
        .unwrap();

    files::delete(&file).await.unwrap();
    assert!(!file.exists());

    assert_eq!(
        state_file.read().as_ref(),
        &Token::default(),
        "a deleted file should still be read from memory"
    );
}
