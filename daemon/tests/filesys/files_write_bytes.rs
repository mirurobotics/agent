// internal crates
use super::*;

#[tokio::test]
async fn doesnt_exist() {
    let write_funcs = &[write_bytes_atomic, write_bytes_non_atomic];
    for write_bytes in write_funcs {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        write_bytes(&file, b"arglebargle", Overwrite::Deny)
            .await
            .unwrap();
        assert_eq!(files::read_bytes(&file).await.unwrap(), b"arglebargle");
    }
}

#[tokio::test]
async fn parent_doesnt_exist() {
    for write_bytes in [write_bytes_atomic, write_bytes_non_atomic] {
        let dir = test_dirs::temp("testing").unwrap();
        let subdir = dir.subdir(PathBuf::from("nested").join("subdir"));
        let file = subdir.file("test-file");
        write_bytes(&file, b"arglebargle", Overwrite::Deny)
            .await
            .unwrap();
        assert_eq!(files::read_bytes(&file).await.unwrap(), b"arglebargle");
    }
}

#[tokio::test]
async fn exists_overwrite_false() {
    for write_bytes in [write_bytes_atomic, write_bytes_non_atomic] {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        write_bytes(&file, b"arglebargle", Overwrite::Deny)
            .await
            .unwrap();
        assert_eq!(files::read_bytes(&file).await.unwrap(), b"arglebargle");

        assert!(matches!(
            write_bytes(&file, b"arglebargle", Overwrite::Deny)
                .await
                .unwrap_err(),
            FileSysErr::InvalidFileOverwriteErr { .. }
        ));
    }
}

#[tokio::test]
async fn exists_overwrite_true() {
    for write_bytes in [write_bytes_atomic, write_bytes_non_atomic] {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        write_bytes(&file, b"arglebargle", Overwrite::Deny)
            .await
            .unwrap();
        assert_eq!(files::read_bytes(&file).await.unwrap(), b"arglebargle");

        write_bytes(&file, b"arglebargle", Overwrite::Allow)
            .await
            .unwrap();
        assert_eq!(files::read_bytes(&file).await.unwrap(), b"arglebargle");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn honors_mode_atomic() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");
    files::write_bytes(
        &file,
        b"secret",
        WriteOptions {
            overwrite: Overwrite::Allow,
            atomic: Atomic::Yes,
            mode: Some(0o600),
        },
    )
    .await
    .unwrap();
    let perms = files::permissions(&file).await.unwrap();
    assert_eq!(perms.mode() & 0o777, 0o600);
}

#[cfg(unix)]
#[tokio::test]
async fn honors_mode_non_atomic() {
    let dir = test_dirs::temp("testing").unwrap();
    let file = dir.file("test-file");
    files::write_bytes(
        &file,
        b"secret",
        WriteOptions {
            overwrite: Overwrite::Allow,
            atomic: Atomic::No,
            mode: Some(0o600),
        },
    )
    .await
    .unwrap();
    let perms = files::permissions(&file).await.unwrap();
    assert_eq!(perms.mode() & 0o777, 0o600);
}

fn write_bytes_atomic(
    file: &filesys::File,
    buf: &[u8],
    overwrite: Overwrite,
) -> std::pin::Pin<Box<dyn Future<Output = Result<(), FileSysErr>> + Send>> {
    let file = file.clone();
    let buf = buf.to_vec();
    Box::pin(async move {
        files::write_bytes(
            &file,
            &buf,
            WriteOptions {
                overwrite,
                atomic: Atomic::Yes,
                mode: None,
            },
        )
        .await
    })
}

fn write_bytes_non_atomic(
    file: &filesys::File,
    buf: &[u8],
    overwrite: Overwrite,
) -> std::pin::Pin<Box<dyn Future<Output = Result<(), FileSysErr>> + Send>> {
    let file = file.clone();
    let buf = buf.to_vec();
    Box::pin(async move {
        files::write_bytes(
            &file,
            &buf,
            WriteOptions {
                overwrite,
                atomic: Atomic::No,
                mode: None,
            },
        )
        .await
    })
}
