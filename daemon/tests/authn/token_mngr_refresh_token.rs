// internal crates
use super::*;

#[tokio::test]
async fn after_shutdown() {
    let (_dir, token_mngr, worker_handle) = setup(MockClient::default()).await;
    token_mngr.shutdown().await.unwrap();
    worker_handle.await.unwrap();

    let result = token_mngr.refresh_token().await;
    assert!(matches!(result, Err(AuthnErr::SendActorMessageErr(_))));
}

#[tokio::test]
async fn invalid_timestamp() {
    let mock_client = MockClient {
        issue_device_token_fn: Box::new(|| {
            Ok(TokenResponse {
                token: "token".to_string(),
                expires_at: "not-a-valid-timestamp".to_string(),
            })
        }),
        ..Default::default()
    };
    let (_dir, token_mngr, worker_handle) = setup_with_rsa(mock_client).await;

    let result = token_mngr.refresh_token().await.unwrap_err();
    assert!(matches!(result, AuthnErr::TimestampConversionErr(_)));
    token_mngr.shutdown().await.unwrap();
    worker_handle.await.unwrap();
}

#[tokio::test]
async fn invalid_private_key() {
    let mock_client = MockClient {
        issue_device_token_fn: Box::new(|| {
            Ok(TokenResponse {
                token: "token".to_string(),
                expires_at: Utc::now().to_rfc3339(),
            })
        }),
        ..Default::default()
    };
    let (_dir, token_mngr, worker_handle) = setup(mock_client).await;

    let result = token_mngr.refresh_token().await.unwrap_err();
    assert!(matches!(result, AuthnErr::CryptErr(_)));
    token_mngr.shutdown().await.unwrap();
    worker_handle.await.unwrap();
}

#[tokio::test]
async fn http_client_error() {
    let mock_client = MockClient {
        issue_device_token_fn: Box::new(|| Err(app_err())),
        ..Default::default()
    };
    let (_dir, token_mngr, worker_handle) = setup_with_rsa(mock_client).await;

    let result = token_mngr.refresh_token().await.unwrap_err();
    assert!(matches!(result, AuthnErr::HTTPErr(_)));
    token_mngr.shutdown().await.unwrap();
    worker_handle.await.unwrap();
}

#[tokio::test]
async fn success() {
    let expires_at = Utc::now() + Duration::days(1);
    let mock_client = MockClient {
        issue_device_token_fn: Box::new(move || {
            Ok(TokenResponse {
                token: "token".to_string(),
                expires_at: expires_at.to_rfc3339(),
            })
        }),
        ..Default::default()
    };
    let (_dir, token_mngr, worker_handle) = setup_with_rsa(mock_client).await;

    token_mngr.refresh_token().await.unwrap();
    let token = token_mngr.get_token().await.unwrap();
    assert_eq!(token.token, "token");
    assert_eq!(token.expires_at, expires_at);
    token_mngr.shutdown().await.unwrap();
    worker_handle.await.unwrap();
}

#[tokio::test]
async fn success_token_file_deleted() {
    let expires_at = Utc::now() + Duration::days(1);
    let mock_client = MockClient {
        issue_device_token_fn: Box::new(move || {
            Ok(TokenResponse {
                token: "token".to_string(),
                expires_at: expires_at.to_rfc3339(),
            })
        }),
        ..Default::default()
    };
    let (dir, token_mngr, worker_handle) = setup_with_rsa(mock_client).await;

    files::delete(&dir.file("token.json")).await.unwrap();

    token_mngr
        .refresh_token()
        .await
        .expect("the refresh should use the token in memory");
    let token = token_mngr.get_token().await.unwrap();
    assert_eq!(token.token, "token");
    assert_eq!(token.expires_at, expires_at);
    token_mngr.shutdown().await.unwrap();
    worker_handle.await.unwrap();
}

#[tokio::test]
async fn sequential_refreshes_update_token() {
    let call_count = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let call_count_clone = call_count.clone();
    let mock_client = MockClient {
        issue_device_token_fn: Box::new(move || {
            let call_index = call_count_clone.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(TokenResponse {
                token: format!("token-{call_index}"),
                expires_at: (Utc::now() + Duration::days(1)).to_rfc3339(),
            })
        }),
        ..Default::default()
    };
    let (_dir, token_mngr, worker_handle) = setup_with_rsa(mock_client).await;

    token_mngr.refresh_token().await.unwrap();
    let token = token_mngr.get_token().await.unwrap();
    assert_eq!(token.token, "token-0");

    token_mngr.refresh_token().await.unwrap();
    let token = token_mngr.get_token().await.unwrap();
    assert_eq!(token.token, "token-1");
    token_mngr.shutdown().await.unwrap();
    worker_handle.await.unwrap();
}
