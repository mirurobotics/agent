// standard crates
use std::sync::Arc;

// internal crates
use crate::mocks::http_client::{app_err, MockClient};
use crate::test_utils::filesys::dirs as test_dirs;
use backend_api::models::TokenResponse;
use miru_daemon::authn::{token_mngr::TokenFile, AuthnErr, Token, TokenManager, TokenManagerExt};
use miru_daemon::crypt::rsa;
use miru_daemon::filesys::{files, Overwrite, WriteOptions};
use miru_daemon::http;

// external crates
use chrono::{Duration, Utc};
use tokio::task::JoinHandle;

struct Fixture {
    dir: test_dirs::TempDir,
    token_mngr: TokenManager,
    worker_task: JoinHandle<()>,
}

async fn setup(mock_client: MockClient) -> Fixture {
    let dir = test_dirs::temp("testing").unwrap();
    let token_file = TokenFile::new_with_default(dir.file("token.json"), Token::default())
        .await
        .unwrap();
    let private_key_file = dir.file("private_key.pem");
    files::write_string(&private_key_file, "private_key", WriteOptions::default())
        .await
        .unwrap();
    let public_key_file = dir.file("public_key.pem");
    files::write_string(&public_key_file, "public_key", WriteOptions::default())
        .await
        .unwrap();
    let actor = TokenManager::spawn(
        32,
        Arc::new(mock_client),
        token_file,
        private_key_file,
        public_key_file,
    )
    .unwrap();
    Fixture {
        dir,
        token_mngr: actor.handle,
        worker_task: actor.worker_task,
    }
}

async fn setup_with_rsa(mock_client: MockClient) -> Fixture {
    let dir = test_dirs::temp("testing").unwrap();
    let token_file = TokenFile::new_with_default(dir.file("token.json"), Token::default())
        .await
        .unwrap();
    let private_key_file = dir.file("private_key.pem");
    let public_key_file = dir.file("public_key.pem");
    rsa::gen_key_pair(
        rsa::KeySize::Rsa4096,
        &private_key_file,
        &public_key_file,
        Overwrite::Allow,
    )
    .await
    .unwrap();
    let actor = TokenManager::spawn(
        32,
        Arc::new(mock_client),
        token_file,
        private_key_file,
        public_key_file,
    )
    .unwrap();
    Fixture {
        dir,
        token_mngr: actor.handle,
        worker_task: actor.worker_task,
    }
}

pub mod spawn {
    use super::*;

    #[tokio::test]
    async fn token_file_does_not_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let token_file = TokenFile::new_with_default(dir.file("token.json"), Token::default())
            .await
            .unwrap();
        files::delete(&token_file.file).await.unwrap();
        let private_key_file = dir.file("private_key.pem");
        files::write_string(&private_key_file, "private_key", WriteOptions::default())
            .await
            .unwrap();
        let public_key_file = dir.file("public_key.pem");
        files::write_string(&public_key_file, "public_key", WriteOptions::default())
            .await
            .unwrap();

        let http_client = http::Client::new("doesntmatter").unwrap();
        let result = TokenManager::spawn(
            32,
            Arc::new(http_client),
            token_file,
            private_key_file,
            public_key_file,
        )
        .unwrap_err();
        assert!(matches!(result, AuthnErr::FileSysErr(_)));
    }

    #[tokio::test]
    async fn private_key_file_does_not_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let token_file = TokenFile::new_with_default(dir.file("token.json"), Token::default())
            .await
            .unwrap();
        let public_key_file = dir.file("public_key.pem");
        files::write_string(&public_key_file, "public_key", WriteOptions::default())
            .await
            .unwrap();

        let http_client = http::Client::new("doesntmatter").unwrap();
        let result = TokenManager::spawn(
            32,
            Arc::new(http_client),
            token_file,
            dir.file("private_key.pem"),
            public_key_file,
        )
        .unwrap_err();
        assert!(matches!(result, AuthnErr::FileSysErr(_)));
    }

    #[tokio::test]
    async fn public_key_file_does_not_exist() {
        let dir = test_dirs::temp("testing").unwrap();
        let token_file = TokenFile::new_with_default(dir.file("token.json"), Token::default())
            .await
            .unwrap();
        let private_key_file = dir.file("private_key.pem");
        files::write_string(&private_key_file, "private_key", WriteOptions::default())
            .await
            .unwrap();

        let http_client = http::Client::new("doesntmatter").unwrap();
        let result = TokenManager::spawn(
            32,
            Arc::new(http_client),
            token_file,
            private_key_file,
            dir.file("public_key.pem"),
        )
        .unwrap_err();
        assert!(matches!(result, AuthnErr::FileSysErr(_)));
    }

    #[tokio::test]
    async fn success() {
        let fixture = setup_with_rsa(MockClient::default()).await;
        fixture.token_mngr.shutdown().await.unwrap();
        fixture.worker_task.await.unwrap();
    }
}

pub mod shutdown {
    use super::*;

    #[tokio::test]
    async fn shutdown() {
        let fixture = setup(MockClient::default()).await;
        fixture.token_mngr.shutdown().await.unwrap();
        fixture.worker_task.await.unwrap();
    }

    #[tokio::test]
    async fn after_shutdown() {
        let fixture = setup(MockClient::default()).await;
        fixture.token_mngr.shutdown().await.unwrap();
        fixture.worker_task.await.unwrap();

        let result = fixture.token_mngr.shutdown().await;
        assert!(matches!(result, Err(AuthnErr::SendActorMessageErr(_))));
    }
}

pub mod get_token {
    use super::*;

    #[tokio::test]
    async fn success() {
        let fixture = setup(MockClient::default()).await;
        let token = fixture.token_mngr.get_token().await.unwrap();
        assert_eq!(token.as_ref(), &Token::default());
        fixture.token_mngr.shutdown().await.unwrap();
        fixture.worker_task.await.unwrap();
    }

    #[tokio::test]
    async fn after_shutdown() {
        let fixture = setup(MockClient::default()).await;
        fixture.token_mngr.shutdown().await.unwrap();
        fixture.worker_task.await.unwrap();

        let result = fixture.token_mngr.get_token().await;
        assert!(matches!(result, Err(AuthnErr::SendActorMessageErr(_))));
    }
}

#[path = "token_mngr_refresh_token.rs"]
pub mod refresh_token;

pub mod arc_delegation {
    use super::*;

    #[tokio::test]
    async fn get_token_via_arc() {
        let fixture = setup(MockClient::default()).await;
        let arc_mngr = Arc::new(fixture.token_mngr);
        let token = arc_mngr.get_token().await.unwrap();
        assert_eq!(token.as_ref(), &Token::default());
        arc_mngr.shutdown().await.unwrap();
        fixture.worker_task.await.unwrap();
    }

    #[tokio::test]
    async fn refresh_token_via_arc() {
        let expires_at = Utc::now() + Duration::days(1);
        let mock_client = MockClient {
            issue_device_token_fn: Box::new(move || {
                Ok(TokenResponse {
                    token: "arc-token".to_string(),
                    expires_at: expires_at.to_rfc3339(),
                })
            }),
            ..Default::default()
        };
        let fixture = setup_with_rsa(mock_client).await;
        let arc_mngr = Arc::new(fixture.token_mngr);
        arc_mngr.refresh_token().await.unwrap();
        let token = arc_mngr.get_token().await.unwrap();
        assert_eq!(token.token, "arc-token");
        arc_mngr.shutdown().await.unwrap();
        fixture.worker_task.await.unwrap();
    }

    #[tokio::test]
    async fn shutdown_via_arc() {
        let fixture = setup(MockClient::default()).await;
        let arc_mngr = Arc::new(fixture.token_mngr);
        arc_mngr.shutdown().await.unwrap();
        fixture.worker_task.await.unwrap();
    }
}
