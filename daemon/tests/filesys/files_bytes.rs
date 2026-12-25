// internal crates
use super::*;

pub mod write_bytes {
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

    #[tokio::test]
    async fn a_directory_cannot_be_opened_for_writing() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = filesys::File::new(dir.path().clone());

        let result = write_bytes_non_atomic(&file, b"arglebargle", Overwrite::Allow).await;

        assert!(matches!(result, Err(FileSysErr::OpenFileErr(_))));
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_full_disk_fails_the_write() {
        let result = write_bytes_non_atomic(&full_disk(), b"arglebargle", Overwrite::Allow).await;

        assert!(matches!(result, Err(FileSysErr::WriteFileErr(_))));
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
}

pub mod append_bytes {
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
    async fn a_directory_cannot_be_opened_for_appending() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = filesys::File::new(dir.path().clone());

        let result = files::append_bytes(&file, b"hello", filesys::AppendOptions::default()).await;

        assert!(matches!(result, Err(FileSysErr::OpenFileErr(_))));
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_full_disk_fails_the_append() {
        for opts in [
            filesys::AppendOptions::default(),
            filesys::AppendOptions::SYNC,
        ] {
            let result = files::append_bytes(&full_disk(), b"hello", opts).await;

            let Err(FileSysErr::WriteFileErr(err)) = result else {
                panic!("{opts:?}: expected WriteFileErr, got {result:?}");
            };
            assert_eq!(err.source.kind(), std::io::ErrorKind::StorageFull);
        }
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
}

#[cfg(target_os = "linux")]
fn full_disk() -> filesys::File {
    filesys::File::new("/dev/full")
}
