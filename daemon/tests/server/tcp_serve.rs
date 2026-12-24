// internal crates
use super::*;

#[tokio::test]
async fn serves_routes_over_loopback() {
    let fixture = Fixture::new("tcp_serves_routes_over_loopback").await;
    let RunningServer { addr, handle } = start(&fixture).await;

    let response = no_proxy_client()
        .get(health_url(addr))
        .bearer_auth(fixture.token())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::OK);

    stop(&fixture, handle).await;
}

#[tokio::test]
async fn rejects_foreign_host() {
    let fixture = Fixture::new("tcp_rejects_foreign_host").await;
    let RunningServer { addr, handle } = start(&fixture).await;

    let response = no_proxy_client()
        .get(health_url(addr))
        .header(
            reqwest::header::HOST,
            format!("attacker.example:{}", addr.port()),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::FORBIDDEN);

    stop(&fixture, handle).await;
}

#[tokio::test]
async fn rejects_missing_token() {
    let fixture = Fixture::new("tcp_rejects_missing_token").await;
    let RunningServer { addr, handle } = start(&fixture).await;

    let response = no_proxy_client()
        .get(health_url(addr))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::UNAUTHORIZED);
    assert_eq!(
        response
            .headers()
            .get(reqwest::header::WWW_AUTHENTICATE)
            .unwrap(),
        "Bearer"
    );

    stop(&fixture, handle).await;
}

#[tokio::test]
async fn rejects_wrong_token() {
    let fixture = Fixture::new("tcp_rejects_wrong_token").await;
    let RunningServer { addr, handle } = start(&fixture).await;

    let response = no_proxy_client()
        .get(health_url(addr))
        .bearer_auth(BearerToken::generate().unwrap().expose())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::UNAUTHORIZED);

    stop(&fixture, handle).await;
}

#[tokio::test]
async fn foreign_host_with_valid_token_is_403() {
    let fixture = Fixture::new("tcp_foreign_host_with_valid_token").await;
    let RunningServer { addr, handle } = start(&fixture).await;

    let response = no_proxy_client()
        .get(health_url(addr))
        .bearer_auth(fixture.token())
        .header(
            reqwest::header::HOST,
            format!("attacker.example:{}", addr.port()),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::FORBIDDEN);

    stop(&fixture, handle).await;
}

#[tokio::test]
async fn sse_streams_heartbeat_with_token() {
    let fixture = Fixture::new("tcp_sse_streams_heartbeat_with_token").await;
    let RunningServer { addr, handle } = start(&fixture).await;

    let url = format!("http://{addr}/{}/events", ApiVersion::API_VERSION);
    let mut response = no_proxy_client()
        .get(url)
        .bearer_auth(fixture.token())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(
        content_type.starts_with("text/event-stream"),
        "unexpected content type: {content_type}"
    );

    let chunk = tokio::time::timeout(Duration::from_secs(5), response.chunk())
        .await
        .expect("no SSE bytes within 5s")
        .unwrap()
        .expect("SSE stream ended before the heartbeat");
    let text = String::from_utf8_lossy(&chunk);
    assert!(text.contains("heartbeat"), "unexpected first chunk: {text}");

    drop(response);
    stop(&fixture, handle).await;
}

#[tokio::test]
async fn sse_without_token_is_401() {
    let fixture = Fixture::new("tcp_sse_without_token_is_401").await;
    let RunningServer { addr, handle } = start(&fixture).await;

    let url = format!("http://{addr}/{}/events", ApiVersion::API_VERSION);
    let response = no_proxy_client().get(url).send().await.unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::UNAUTHORIZED);

    stop(&fixture, handle).await;
}
