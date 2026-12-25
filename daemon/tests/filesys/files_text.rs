// standard crates
use std::collections::HashMap;

// internal crates
use super::*;

pub mod write_string {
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
}

mod write_json {
    use super::*;

    #[tokio::test]
    async fn doesnt_exist() {
        for write_json in [write_json_atomic, write_json_non_atomic] {
            let dir = test_dirs::temp("testing").unwrap();
            let file = dir.file("test-file");
            let data = json!({
                "name": "test",
                "value": 42
            });
            write_json(&file, &data, Overwrite::Deny).await.unwrap();
            let read_data: serde_json::Value = files::read_json(&file).await.unwrap();
            assert_eq!(read_data, data);
        }
    }

    #[tokio::test]
    async fn parent_doesnt_exist() {
        for write_json in [write_json_atomic, write_json_non_atomic] {
            let dir = test_dirs::temp("testing").unwrap();
            let subdir = dir.subdir(PathBuf::from("nested").join("subdir"));
            let file = subdir.file("test-file");
            let data = json!({
            "name": "test",
            "value": 42
            });
            write_json(&file, &data, Overwrite::Deny).await.unwrap();
            let read_data: serde_json::Value = files::read_json(&file).await.unwrap();
            assert_eq!(read_data, data);
        }
    }

    #[tokio::test]
    async fn exists_overwrite_false() {
        for write_json in [write_json_atomic, write_json_non_atomic] {
            let dir = test_dirs::temp("testing").unwrap();
            let file = dir.file("test-file");
            let data = json!({
            "name": "test",
            "value": 42
            });
            write_json(&file, &data, Overwrite::Deny).await.unwrap();
            let read_data: serde_json::Value = files::read_json(&file).await.unwrap();
            assert_eq!(read_data, data);

            let new_data = json!({
                "name": "updated",
                "value": 100
            });
            assert!(matches!(
                write_json(&file, &new_data, Overwrite::Deny)
                    .await
                    .unwrap_err(),
                FileSysErr::InvalidFileOverwriteErr { .. }
            ));
        }
    }

    #[tokio::test]
    async fn exists_overwrite_true() {
        for write_json in [write_json_atomic, write_json_non_atomic] {
            let dir = test_dirs::temp("testing").unwrap();
            let file = dir.file("test-file");
            let data = json!({
            "name": "test",
            "value": 42
            });
            write_json(&file, &data, Overwrite::Deny).await.unwrap();
            let read_data: serde_json::Value = files::read_json(&file).await.unwrap();
            assert_eq!(read_data, data);

            let new_data = json!({
                "name": "updated",
                "value": 100
            });
            write_json(&file, &new_data, Overwrite::Allow)
                .await
                .unwrap();
            let read_data: serde_json::Value = files::read_json(&file).await.unwrap();
            assert_eq!(read_data, new_data);
        }
    }

    #[tokio::test]
    async fn unserializable_value_writes_nothing() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        let unserializable = HashMap::from([((1, 2), "tuple key")]);

        let result = files::write_json(&file, &unserializable, WriteOptions::default()).await;

        assert!(matches!(result, Err(FileSysErr::ParseJSONErr(_))));
        assert!(!file.exists());
    }

    fn write_json_atomic(
        file: &filesys::File,
        data: &serde_json::Value,
        overwrite: Overwrite,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<(), FileSysErr>> + Send>> {
        let file = file.clone();
        let data = data.clone();
        Box::pin(async move {
            files::write_json(
                &file,
                &data,
                WriteOptions {
                    overwrite,
                    atomic: Atomic::Yes,
                    mode: None,
                },
            )
            .await
        })
    }

    fn write_json_non_atomic(
        file: &filesys::File,
        data: &serde_json::Value,
        overwrite: Overwrite,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<(), FileSysErr>> + Send>> {
        let file = file.clone();
        let data = data.clone();
        Box::pin(async move {
            files::write_json(
                &file,
                &data,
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
