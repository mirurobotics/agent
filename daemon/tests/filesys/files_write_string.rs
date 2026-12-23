// internal crates
use super::*;

#[tokio::test]
async fn doesnt_exist() {
    for write_string in [write_string_atomic, write_string_non_atomic] {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        write_string(&file, "hello world", Overwrite::Deny)
            .await
            .unwrap();
        assert_eq!(files::read_string(&file).await.unwrap(), "hello world");
    }
}

#[tokio::test]
async fn parent_doesnt_exist() {
    for write_string in [write_string_atomic, write_string_non_atomic] {
        let dir = test_dirs::temp("testing").unwrap();
        let subdir = dir.subdir(PathBuf::from("nested").join("subdir"));
        let file = subdir.file("test-file");
        write_string(&file, "hello world", Overwrite::Deny)
            .await
            .unwrap();
        assert_eq!(files::read_string(&file).await.unwrap(), "hello world");
    }
}

#[tokio::test]
async fn exists_overwrite_false() {
    for write_string in [write_string_atomic, write_string_non_atomic] {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        write_string(&file, "hello world", Overwrite::Deny)
            .await
            .unwrap();
        assert_eq!(files::read_string(&file).await.unwrap(), "hello world");

        assert!(matches!(
            write_string(&file, "new content", Overwrite::Deny)
                .await
                .unwrap_err(),
            FileSysErr::InvalidFileOverwriteErr { .. }
        ));
    }
}

#[tokio::test]
async fn exists_overwrite_true() {
    for write_string in [write_string_atomic, write_string_non_atomic] {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        write_string(&file, "hello world", Overwrite::Deny)
            .await
            .unwrap();
        assert_eq!(files::read_string(&file).await.unwrap(), "hello world");

        write_string(&file, "new content", Overwrite::Allow)
            .await
            .unwrap();
        assert_eq!(files::read_string(&file).await.unwrap(), "new content");
    }
}

fn write_string_atomic(
    file: &filesys::File,
    text: &str,
    overwrite: Overwrite,
) -> std::pin::Pin<Box<dyn Future<Output = Result<(), FileSysErr>> + Send>> {
    let file = file.clone();
    let text = text.to_string();
    Box::pin(async move {
        files::write_string(
            &file,
            &text,
            WriteOptions {
                overwrite,
                atomic: Atomic::Yes,
                mode: None,
            },
        )
        .await
    })
}

fn write_string_non_atomic(
    file: &filesys::File,
    text: &str,
    overwrite: Overwrite,
) -> std::pin::Pin<Box<dyn Future<Output = Result<(), FileSysErr>> + Send>> {
    let file = file.clone();
    let text = text.to_string();
    Box::pin(async move {
        files::write_string(
            &file,
            &text,
            WriteOptions {
                overwrite,
                atomic: Atomic::No,
                mode: None,
            },
        )
        .await
    })
}
