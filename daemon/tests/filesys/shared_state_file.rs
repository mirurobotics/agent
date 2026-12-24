// internal crates
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::authn::token::{Token, Updates};
use miru_daemon::filesys::{
    files, shared_state_file::SharedStateFile, FileSysErr, PathExt, WriteOptions,
};

// external crates
use chrono::{Duration, Utc};
#[allow(unused_imports)]
use tracing::{debug, error, info, trace, warn};

type SharedTokenFile = SharedStateFile<Token, Updates>;

pub mod spawn {
    use super::*;

    #[tokio::test]
    async fn doesnt_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");
        let result = SharedTokenFile::spawn(64, file).await;
        assert!(matches!(result, Err(FileSysErr::PathDoesNotExistErr(_))));
    }

    #[tokio::test]
    async fn exists_invalid_data() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        files::write_string(&file, "invalid-data", WriteOptions::default())
            .await
            .unwrap();

        let result = SharedTokenFile::spawn(64, file).await;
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

        let state_file = SharedTokenFile::spawn(64, file).await.unwrap().handle;
        assert_eq!(state_file.read().await.unwrap().as_ref(), &token);
    }
}

pub mod spawn_with_default {
    use super::*;

    #[tokio::test]
    async fn doesnt_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let state_file = SharedTokenFile::spawn_with_default(64, file, Token::default())
            .await
            .unwrap()
            .handle;
        assert_eq!(state_file.read().await.unwrap().as_ref(), &Token::default());
    }

    #[tokio::test]
    async fn exists_invalid_data() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        files::write_string(&file, "invalid-data", WriteOptions::default())
            .await
            .unwrap();

        let state_file = SharedTokenFile::spawn_with_default(64, file, Token::default())
            .await
            .unwrap()
            .handle;
        assert_eq!(state_file.read().await.unwrap().as_ref(), &Token::default());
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

        let state_file = SharedTokenFile::spawn_with_default(64, file, Token::default())
            .await
            .unwrap()
            .handle;
        assert_eq!(state_file.read().await.unwrap().as_ref(), &token);
    }
}

pub mod shutdown {
    use super::*;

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

        let actor = SharedTokenFile::spawn_with_default(64, file, Token::default())
            .await
            .unwrap();
        assert_eq!(actor.handle.read().await.unwrap().as_ref(), &token);

        actor.handle.shutdown().await.unwrap();
        actor.worker_task.await.unwrap();
    }
}

pub mod after_shutdown {
    use super::*;

    #[tokio::test]
    async fn read_fails() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let actor = SharedTokenFile::spawn_with_default(64, file, Token::default())
            .await
            .unwrap();

        actor.handle.shutdown().await.unwrap();
        actor.worker_task.await.unwrap();

        assert!(matches!(
            actor.handle.read().await.unwrap_err(),
            FileSysErr::SendActorMessageErr { .. }
        ));
    }

    #[tokio::test]
    async fn write_fails() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let actor = SharedTokenFile::spawn_with_default(64, file, Token::default())
            .await
            .unwrap();

        actor.handle.shutdown().await.unwrap();
        actor.worker_task.await.unwrap();

        assert!(matches!(
            actor.handle.write(Token::default()).await.unwrap_err(),
            FileSysErr::SendActorMessageErr { .. }
        ));
    }

    #[tokio::test]
    async fn patch_fails() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let actor = SharedTokenFile::spawn_with_default(64, file, Token::default())
            .await
            .unwrap();

        actor.handle.shutdown().await.unwrap();
        actor.worker_task.await.unwrap();

        let updates = Updates {
            token: Some("new-token".to_string()),
            expires_at: None,
        };
        assert!(matches!(
            actor.handle.patch(updates).await.unwrap_err(),
            FileSysErr::SendActorMessageErr { .. }
        ));
    }

    #[tokio::test]
    async fn double_shutdown_fails() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let actor = SharedTokenFile::spawn_with_default(64, file, Token::default())
            .await
            .unwrap();

        actor.handle.shutdown().await.unwrap();
        actor.worker_task.await.unwrap();

        assert!(matches!(
            actor.handle.shutdown().await.unwrap_err(),
            FileSysErr::SendActorMessageErr { .. }
        ));
    }

    #[tokio::test]
    async fn read_queued_behind_shutdown_fails() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let state_file = SharedTokenFile::spawn_with_default(64, file, Token::default())
            .await
            .unwrap()
            .handle;

        let (stopped, read) = tokio::join!(state_file.shutdown(), state_file.read());

        stopped.unwrap();
        assert!(matches!(
            read.unwrap_err(),
            FileSysErr::ReceiveActorMessageErr { .. }
        ));
    }
}

pub mod read {
    use super::*;

    #[tokio::test]
    async fn exists() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let state_file = SharedTokenFile::spawn_with_default(64, file, Token::default())
            .await
            .unwrap()
            .handle;
        assert_eq!(state_file.read().await.unwrap().as_ref(), &Token::default());
    }

    #[tokio::test]
    async fn file_deleted() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let state_file = SharedTokenFile::spawn_with_default(64, file.clone(), Token::default())
            .await
            .unwrap()
            .handle;

        files::delete(&file).await.unwrap();
        assert!(!file.exists());

        assert_eq!(
            state_file.read().await.unwrap().as_ref(),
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

        let state_file = SharedTokenFile::spawn_with_default(64, file.clone(), Token::default())
            .await
            .unwrap()
            .handle;
        assert_eq!(state_file.read().await.unwrap().as_ref(), &Token::default());

        let token = Token {
            token: "test-token".to_string(),
            expires_at: Utc::now() + Duration::days(1),
        };
        state_file.write(token.clone()).await.unwrap();
        assert_eq!(state_file.read().await.unwrap().as_ref(), &token);
    }

    #[tokio::test]
    async fn file_deleted() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let state_file = SharedTokenFile::spawn_with_default(64, file.clone(), Token::default())
            .await
            .unwrap()
            .handle;
        assert_eq!(state_file.read().await.unwrap().as_ref(), &Token::default());

        files::delete(&file).await.unwrap();
        assert!(!file.exists());

        let token = Token {
            token: "test-token".to_string(),
            expires_at: Utc::now() + Duration::days(1),
        };
        state_file.write(token.clone()).await.unwrap();
        assert_eq!(state_file.read().await.unwrap().as_ref(), &token);
    }
}

pub mod patch {
    use super::*;

    #[tokio::test]
    async fn exists() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let state_file = SharedTokenFile::spawn_with_default(64, file.clone(), Token::default())
            .await
            .unwrap()
            .handle;
        assert_eq!(state_file.read().await.unwrap().as_ref(), &Token::default());

        let updates = Updates {
            token: Some("test-token".to_string()),
            expires_at: Some(Utc::now() + Duration::days(1)),
        };
        let expected = Token {
            token: updates.token.clone().unwrap(),
            expires_at: updates.expires_at.unwrap(),
        };
        state_file.patch(updates).await.unwrap();
        assert_eq!(&expected, state_file.read().await.unwrap().as_ref());
    }

    #[tokio::test]
    async fn no_op_skips_write() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let token = Token {
            token: "test-token".to_string(),
            expires_at: Utc::now() + Duration::days(1),
        };
        files::write_json(&file, &token, WriteOptions::default())
            .await
            .unwrap();

        let actor = SharedTokenFile::spawn(64, file.clone()).await.unwrap();

        files::delete(&file).await.unwrap();
        assert!(!file.exists());

        actor.handle.patch(Updates::empty()).await.unwrap();
        assert_eq!(actor.handle.read().await.unwrap().as_ref(), &token);

        assert!(!file.exists(), "an empty patch should not write");
    }

    #[tokio::test]
    async fn file_deleted() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = dir.file("test-file");

        let state_file = SharedTokenFile::spawn_with_default(64, file.clone(), Token::default())
            .await
            .unwrap()
            .handle;
        assert_eq!(state_file.read().await.unwrap().as_ref(), &Token::default());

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
        assert_eq!(&expected, state_file.read().await.unwrap().as_ref());
    }
}
