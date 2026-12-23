// internal crates
use super::*;
use device_api_v02::models as openapi;

#[tokio::test]
async fn malformed_after_param_returns_400() {
    let fixture = Fixture::new("sse_bad_cursor").await;

    let req = events_request("/v0.2/events?after=notanumber");

    let (status, bytes) = fixture.request(req).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let actual: openapi::ErrorResponse = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual.error.code, "malformed_cursor");
}

#[tokio::test]
async fn malformed_last_event_id_returns_400() {
    let fixture = Fixture::new("sse_bad_lei").await;

    let req = Request::builder()
        .uri("/v0.2/events")
        .header("Last-Event-ID", "invalid")
        .body(Body::empty())
        .unwrap();

    let (status, bytes) = fixture.request(req).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let actual: openapi::ErrorResponse = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual.error.code, "malformed_cursor");
}

#[tokio::test]
async fn expired_cursor_returns_410() {
    let opts = SpawnOptions {
        max_retained: 4,
        ..SpawnOptions::default()
    };
    let fixture = Fixture::with_hub_opts("sse_expired_cursor", opts).await;

    for _ in 0..6 {
        fixture.event_hub().publish(deployed()).await.unwrap();
    }

    let req = events_request("/v0.2/events?after=1");

    let (status, bytes) = fixture.request(req).await;
    assert_eq!(status, StatusCode::GONE);
    let actual: openapi::ErrorResponse = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual.error.code, "cursor_expired");
}

#[tokio::test]
async fn after_param_takes_precedence_over_last_event_id() {
    let fixture = Fixture::new("sse_after_precedence").await;

    fixture.event_hub().publish(deployed()).await.unwrap();
    fixture.event_hub().publish(deployed()).await.unwrap();
    fixture.event_hub().publish(deployed()).await.unwrap();

    let req = Request::builder()
        .uri("/v0.2/events?after=2")
        .header("Last-Event-ID", "0")
        .header("Accept", "text/event-stream")
        .body(Body::empty())
        .unwrap();

    let (status, body) = fixture.request_sse(req, Duration::from_millis(200)).await;
    assert_eq!(status, StatusCode::OK);

    assert!(
        body.contains("id: 3"),
        "expected event 3 in response, body: {body}"
    );
    assert!(!body.contains("\nid: 1\n"), "should not contain event 1");
    assert!(!body.contains("\nid: 2\n"), "should not contain event 2");
}

#[tokio::test]
async fn non_utf8_last_event_id_returns_400() {
    let fixture = Fixture::new("sse_non_utf8").await;

    let req = Request::builder()
        .uri("/v0.2/events")
        .header("Last-Event-ID", &b"\xff\xfe"[..])
        .body(Body::empty())
        .unwrap();

    let (status, bytes) = fixture.request(req).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let actual: openapi::ErrorResponse = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual.error.code, "malformed_cursor");
}
