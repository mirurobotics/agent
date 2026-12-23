// internal crates
use super::*;

#[tokio::test]
async fn creates_file_when_doesnt_exist() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");
    files::append_bytes(&file, b"hello", filesys::AppendOptions::default())
        .await
        .unwrap();
    assert_eq!(files::read_bytes(&file).await.unwrap(), b"hello");
}

#[tokio::test]
async fn creates_parent_dirs() {
    let dir = test_dirs::temp("testing").unwrap();
    let subdir = dir.subdir(PathBuf::from("nested").join("subdir"));
    let file = subdir.file("test-file");
    files::append_bytes(&file, b"hello", filesys::AppendOptions::default())
        .await
        .unwrap();
    assert_eq!(files::read_bytes(&file).await.unwrap(), b"hello");
}

#[tokio::test]
async fn appends_to_existing_content() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");
    files::append_bytes(&file, b"hello ", filesys::AppendOptions::default())
        .await
        .unwrap();
    files::append_bytes(&file, b"world", filesys::AppendOptions::default())
        .await
        .unwrap();
    assert_eq!(files::read_string(&file).await.unwrap(), "hello world");
}

#[tokio::test]
async fn appends_multiple_lines() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");
    files::append_bytes(&file, b"line1\n", filesys::AppendOptions::default())
        .await
        .unwrap();
    files::append_bytes(&file, b"line2\n", filesys::AppendOptions::default())
        .await
        .unwrap();
    files::append_bytes(&file, b"line3\n", filesys::AppendOptions::default())
        .await
        .unwrap();
    let content = files::read_string(&file).await.unwrap();
    assert_eq!(content, "line1\nline2\nline3\n");
    assert_eq!(content.lines().count(), 3);
}

#[tokio::test]
async fn sync_option_writes_and_persists() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");
    files::append_bytes(&file, b"first\n", filesys::AppendOptions::SYNC)
        .await
        .unwrap();
    files::append_bytes(&file, b"second\n", filesys::AppendOptions::SYNC)
        .await
        .unwrap();
    assert_eq!(files::read_string(&file).await.unwrap(), "first\nsecond\n");
}

#[tokio::test]
async fn empty_buffer_creates_file() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");
    files::append_bytes(&file, b"", filesys::AppendOptions::default())
        .await
        .unwrap();
    assert!(file.exists());
    assert_eq!(files::read_bytes(&file).await.unwrap(), b"");
}

#[tokio::test]
async fn empty_buffer_preserves_existing_content() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");
    files::append_bytes(&file, b"existing", filesys::AppendOptions::default())
        .await
        .unwrap();
    files::append_bytes(&file, b"", filesys::AppendOptions::default())
        .await
        .unwrap();
    assert_eq!(files::read_string(&file).await.unwrap(), "existing");
}
