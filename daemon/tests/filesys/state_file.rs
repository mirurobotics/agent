// internal crates
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::authn::token::{Token, Updates};
use miru_daemon::filesys::{
    dirs, files, state_file::StateFile, Dir, File, FileSysErr, Overwrite, PathExt, WriteOptions,
};

// external crates
use chrono::{Duration, Utc};
#[allow(unused_imports)]
use tracing::{debug, error, info, trace, warn};

type TokenFile = StateFile<Token, Updates>;

pub mod new {
    use super::*;

    #[tokio::test]
    async fn doesnt_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        let result = TokenFile::new(file).await;
        assert!(matches!(result, Err(FileSysErr::PathDoesNotExistErr(_))));
    }

    #[tokio::test]
    async fn exists_invalid_data() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        files::write_string(&file, "invalid-data", WriteOptions::default())
            .await
            .unwrap();

        let result = TokenFile::new(file).await;
        assert!(matches!(result, Err(FileSysErr::ParseJSONErr(_))));
    }

    #[tokio::test]
    async fn exists() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let token = Token {
            token: "test-token".to_string(),
            expires_at: Utc::now() + Duration::days(1),
        };
        files::write_json(&file, &token, WriteOptions::default())
            .await
            .unwrap();

        let state_file = TokenFile::new(file).await.unwrap();
        assert_eq!(state_file.read().as_ref(), &token);
    }
}

#[path = "state_file_new_with_default.rs"]
pub mod new_with_default;

pub mod create {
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
}

pub mod read {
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
}

pub mod write {
    use super::*;

    #[tokio::test]
    async fn exists() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let mut state_file = TokenFile::create(file, &Token::default(), Overwrite::Deny)
            .await
            .unwrap();
        assert_eq!(state_file.read().as_ref(), &Token::default());

        let token = Token {
            token: "test-token".to_string(),
            expires_at: Utc::now() + Duration::days(1),
        };
        state_file.write(token.clone()).await.unwrap();
        assert_eq!(state_file.read().as_ref(), &token);
    }

    #[tokio::test]
    async fn file_deleted() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let mut state_file = TokenFile::create(file.clone(), &Token::default(), Overwrite::Deny)
            .await
            .unwrap();
        assert_eq!(state_file.read().as_ref(), &Token::default());

        files::delete(&file).await.unwrap();
        assert!(!file.exists());

        let token = Token {
            token: "test-token".to_string(),
            expires_at: Utc::now() + Duration::days(1),
        };
        state_file.write(token.clone()).await.unwrap();
        assert_eq!(state_file.read().as_ref(), &token);
    }
}

pub mod patch {
    use super::*;

    #[tokio::test]
    async fn exists() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let mut state_file = TokenFile::create(file, &Token::default(), Overwrite::Deny)
            .await
            .unwrap();
        assert_eq!(state_file.read().as_ref(), &Token::default());

        let updates = Updates {
            token: Some("test-token".to_string()),
            expires_at: Some(Utc::now() + Duration::days(1)),
        };
        let expected = Token {
            token: updates.token.clone().unwrap(),
            expires_at: updates.expires_at.unwrap(),
        };
        state_file.patch(updates).await.unwrap();
        assert_eq!(&expected, state_file.read().as_ref());
    }

    #[tokio::test]
    async fn no_op_skips_write() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let token = Token {
            token: "test-token".to_string(),
            expires_at: Utc::now() + Duration::days(1),
        };
        let mut state_file = TokenFile::create(file.clone(), &token, Overwrite::Deny)
            .await
            .unwrap();

        files::delete(&file).await.unwrap();
        assert!(!file.exists());

        state_file.patch(Updates::empty()).await.unwrap();
        assert_eq!(state_file.read().as_ref(), &token);

        assert!(!file.exists(), "an empty patch should not write");
    }

    #[tokio::test]
    async fn file_deleted() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let mut state_file = TokenFile::create(file.clone(), &Token::default(), Overwrite::Deny)
            .await
            .unwrap();
        assert_eq!(state_file.read().as_ref(), &Token::default());

        files::delete(&file).await.unwrap();
        assert!(!file.exists());

        let updates = Updates {
            token: Some("test-token".to_string()),
            expires_at: Some(Utc::now() + Duration::days(1)),
        };
        let expected = Token {
            token: updates.token.clone().unwrap(),
            expires_at: updates.expires_at.unwrap(),
        };
        state_file.patch(updates).await.unwrap();
        assert_eq!(&expected, state_file.read().as_ref());
    }
}
