// internal crates
use super::*;

#[tokio::test]
async fn after_shutdown() {
    let fixture = setup(MockClient::default()).await;
    fixture.token_mngr.shutdown().await.unwrap();
    fixture.worker_task.await.unwrap();

    let result = fixture.token_mngr.refresh_token().await;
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
    let fixture = setup_with_rsa(mock_client).await;

    let result = fixture.token_mngr.refresh_token().await.unwrap_err();
    assert!(matches!(result, AuthnErr::TimestampConversionErr(_)));
    fixture.token_mngr.shutdown().await.unwrap();
    fixture.worker_task.await.unwrap();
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
    let fixture = setup(mock_client).await;

    let result = fixture.token_mngr.refresh_token().await.unwrap_err();
    assert!(matches!(result, AuthnErr::CryptErr(_)));
    fixture.token_mngr.shutdown().await.unwrap();
    fixture.worker_task.await.unwrap();
}

#[tokio::test]
async fn http_client_error() {
    let mock_client = MockClient {
        issue_device_token_fn: Box::new(|| Err(app_err())),
        ..Default::default()
    };
    let fixture = setup_with_rsa(mock_client).await;

    let result = fixture.token_mngr.refresh_token().await.unwrap_err();
    assert!(matches!(result, AuthnErr::HTTPErr(_)));
    fixture.token_mngr.shutdown().await.unwrap();
    fixture.worker_task.await.unwrap();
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
    let fixture = setup_with_rsa(mock_client).await;

    fixture.token_mngr.refresh_token().await.unwrap();
    let token = fixture.token_mngr.get_token().await.unwrap();
    assert_eq!(token.token, "token");
    assert_eq!(token.expires_at, expires_at);
    fixture.token_mngr.shutdown().await.unwrap();
    fixture.worker_task.await.unwrap();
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
    let fixture = setup_with_rsa(mock_client).await;

    files::delete(&fixture.dir.file("token.json"))
        .await
        .unwrap();

    fixture
        .token_mngr
        .refresh_token()
        .await
        .expect("the refresh should use the token in memory");
    let token = fixture.token_mngr.get_token().await.unwrap();
    assert_eq!(token.token, "token");
    assert_eq!(token.expires_at, expires_at);
    fixture.token_mngr.shutdown().await.unwrap();
    fixture.worker_task.await.unwrap();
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
    let fixture = setup_with_rsa(mock_client).await;

    fixture.token_mngr.refresh_token().await.unwrap();
    let token = fixture.token_mngr.get_token().await.unwrap();
    assert_eq!(token.token, "token-0");

    fixture.token_mngr.refresh_token().await.unwrap();
    let token = fixture.token_mngr.get_token().await.unwrap();
    assert_eq!(token.token, "token-1");
    fixture.token_mngr.shutdown().await.unwrap();
    fixture.worker_task.await.unwrap();
}
