// internal crates
use crate::filesys::{files::*, WriteOptions};
use crate::test_utils::filesys::files::temp;

// ================================ temp ================================= //
#[tokio::test]
async fn temp_file_exists_until_guard_drops() {
    let temp_file = temp("testing").unwrap();

    let path = temp_file.path().clone();
    assert!(path.exists());

    assert_eq!(temp_file.file().path(), &path);
    assert_eq!(temp_file.to_file().path(), &path);

    write_bytes(
        temp_file.file(),
        b"hello temp",
        WriteOptions::OVERWRITE_NONATOMIC,
    )
    .await
    .unwrap();
    let bytes = read_bytes(temp_file.file()).await.unwrap();
    assert_eq!(bytes, b"hello temp");

    drop(temp_file);
    assert!(!path.exists());
}
