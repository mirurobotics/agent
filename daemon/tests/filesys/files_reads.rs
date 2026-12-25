// internal crates
use super::*;

pub mod read_bytes {
    use super::*;

    #[tokio::test]
    async fn unreadable_file() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::write_string(&file, "arglebargle", WriteOptions::default())
            .await
            .unwrap();
        let _denied = make_unreadable(&file);

        let result = files::read_bytes(&file).await;

        assert!(matches!(result, Err(FileSysErr::OpenFileErr(_))));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn directory_at_the_path() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = filesys::File::new(dir.path().clone());

        let result = files::read_bytes(&file).await;

        assert!(matches!(result, Err(FileSysErr::ReadFileErr(_))));
    }

    #[tokio::test]
    async fn read_doesnt_exist() {
        let file = filesys::File::new(PathBuf::from("doesnt_exist").join("test-file.json"));
        assert!(matches!(
            files::read_bytes(&file).await.unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }

    #[tokio::test]
    async fn read_success() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::write_string(&file, "arglebargle", WriteOptions::default())
            .await
            .unwrap();
        assert_eq!(files::read_bytes(&file).await.unwrap(), b"arglebargle");
    }
}

pub mod read_secret_bytes {
    use super::*;

    #[tokio::test]
    async fn unreadable_file() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::write_string(&file, "arglebargle", WriteOptions::default())
            .await
            .unwrap();
        let _denied = make_unreadable(&file);

        let result = files::read_secret_bytes(&file).await;

        assert!(matches!(result, Err(FileSysErr::OpenFileErr(_))));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn directory_at_the_path() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = filesys::File::new(dir.path().clone());

        let result = files::read_secret_bytes(&file).await;

        assert!(matches!(result, Err(FileSysErr::ReadFileErr(_))));
    }

    #[tokio::test]
    async fn read_doesnt_exist() {
        let file = filesys::File::new(PathBuf::from("doesnt_exist").join("test-file.json"));
        assert!(matches!(
            files::read_secret_bytes(&file).await.unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }

    #[tokio::test]
    async fn read_success() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::write_string(&file, "arglebargle", WriteOptions::default())
            .await
            .unwrap();
        assert_eq!(
            files::read_secret_bytes(&file)
                .await
                .unwrap()
                .expose_secret(),
            b"arglebargle"
        );
    }
}

pub mod read_string {
    use super::*;

    #[tokio::test]
    async fn read_doesnt_exist() {
        let file = filesys::File::new(PathBuf::from("doesnt_exist").join("test-file.json"));
        assert!(matches!(
            files::read_string(&file).await.unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }

    #[tokio::test]
    async fn read_success() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::write_string(&file, "arglebargle", WriteOptions::default())
            .await
            .unwrap();
        assert_eq!(files::read_string(&file).await.unwrap(), "arglebargle");
    }

    #[tokio::test]
    async fn read_invalid_utf8() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::append_bytes(
            &file,
            &[0xFF, 0xFE, 0xFD],
            filesys::AppendOptions::default(),
        )
        .await
        .unwrap();
        assert!(matches!(
            files::read_string(&file).await.unwrap_err(),
            FileSysErr::ConvertUTF8Err { .. }
        ));
    }
}

pub mod read_json {
    use super::*;

    #[tokio::test]
    async fn read_doesnt_exist() {
        let file = filesys::File::new(PathBuf::from("doesnt_exist").join("test-file.json"));
        assert!(matches!(
            files::read_json::<String>(&file).await.unwrap_err(),
            FileSysErr::PathDoesNotExistErr { .. }
        ));
    }

    #[tokio::test]
    async fn read_success() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        files::write_string(
            &file,
            "{\"test\": \"arglebargle\"}",
            WriteOptions::default(),
        )
        .await
        .unwrap();
        assert_eq!(
            files::read_json::<serde_json::Value>(&file).await.unwrap(),
            serde_json::json!({"test": "arglebargle"})
        );
    }

    #[tokio::test]
    async fn read_invalid_json() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file.json");
        files::write_string(&file, "not valid json {{{", WriteOptions::default())
            .await
            .unwrap();
        assert!(matches!(
            files::read_json::<serde_json::Value>(&file)
                .await
                .unwrap_err(),
            FileSysErr::ParseJSONErr { .. }
        ));
    }
}

pub mod read_json_with_retry {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn missing_file_is_not_retried() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file.json");

        let start = tokio::time::Instant::now();
        let err = files::read_json_with_retry::<serde_json::Value>(&file)
            .await
            .unwrap_err();

        assert!(matches!(err, FileSysErr::PathDoesNotExistErr { .. }));
        assert_eq!(start.elapsed(), std::time::Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn unparseable_file_is_not_retried() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file.json");
        files::write_string(&file, "not valid json {{{", WriteOptions::default())
            .await
            .unwrap();

        let start = tokio::time::Instant::now();
        let err = files::read_json_with_retry::<serde_json::Value>(&file)
            .await
            .unwrap_err();

        assert!(matches!(err, FileSysErr::ParseJSONErr { .. }));
        assert_eq!(start.elapsed(), std::time::Duration::ZERO);
    }

    // a directory at the path fails every read, so each delay is waited out
    #[tokio::test(start_paused = true)]
    async fn lasting_error_is_retried_after_each_delay() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file.json");
        let blocker = filesys::Dir::new(file.path().clone());
        filesys::dirs::create(&blocker).await.unwrap();

        let start = tokio::time::Instant::now();
        files::read_json_with_retry::<serde_json::Value>(&file)
            .await
            .unwrap_err();

        assert_eq!(
            start.elapsed(),
            std::time::Duration::from_millis(50 + 250 + 1000)
        );
    }
}
