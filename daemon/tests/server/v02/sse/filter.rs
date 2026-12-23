// internal crates
use super::*;

#[tokio::test]
async fn filters_events_by_type() {
    let fixture = Fixture::new("sse_filter").await;

    fixture.event_hub().publish(deployed()).await.unwrap();
    fixture.event_hub().publish(removed()).await.unwrap();
    fixture.event_hub().publish(deployed()).await.unwrap();

    let req = events_request("/v0.2/events?after=0&types=deployment.deployed");

    let (status, body) = fixture.request_sse(req, Duration::from_millis(200)).await;
    assert_eq!(status, StatusCode::OK);

    assert!(
        body.contains("event: deployment.deployed"),
        "expected deployed events, body: {body}"
    );
    assert!(
        !body.contains("event: deployment.removed"),
        "should not contain removed events, body: {body}"
    );
}

#[tokio::test]
async fn multiple_filter() {
    let fixture = Fixture::new("sse_multi_type").await;

    fixture.event_hub().publish(deployed()).await.unwrap();
    fixture.event_hub().publish(removed()).await.unwrap();

    let req = Request::builder()
        .uri("/v0.2/events?after=0&types=deployment.deployed,other.type")
        .header("Accept", "text/event-stream")
        .body(Body::empty())
        .unwrap();

    let (status, body) = fixture.request_sse(req, Duration::from_millis(200)).await;
    assert_eq!(status, StatusCode::OK);

    assert!(
        body.contains("event: deployment.deployed"),
        "expected deployed, body: {body}"
    );
    assert!(
        !body.contains("event: deployment.removed"),
        "should not contain removed events, body: {body}"
    );
}

#[tokio::test]
async fn empty_types_param_returns_all_events() {
    let fixture = Fixture::new("sse_empty_types").await;

    fixture.event_hub().publish(deployed()).await.unwrap();

    let req = events_request("/v0.2/events?after=0&types=");

    let (status, body) = fixture.request_sse(req, Duration::from_millis(200)).await;
    assert_eq!(status, StatusCode::OK);

    assert!(
        body.contains("event: deployment.deployed"),
        "empty types param should return all events, body: {body}"
    );
}

#[tokio::test]
async fn only_commas_types_param_returns_all_events() {
    let fixture = Fixture::new("sse_commas_types").await;

    fixture.event_hub().publish(deployed()).await.unwrap();

    let req = events_request("/v0.2/events?after=0&types=,,,");

    let (status, body) = fixture.request_sse(req, Duration::from_millis(200)).await;
    assert_eq!(status, StatusCode::OK);

    assert!(
        body.contains("event: deployment.deployed"),
        "types=,,, should return all events, body: {body}"
    );
}

#[tokio::test]
async fn types_with_whitespace_are_trimmed() {
    let fixture = Fixture::new("sse_types_ws").await;

    fixture.event_hub().publish(deployed()).await.unwrap();
    fixture.event_hub().publish(removed()).await.unwrap();

    let req = Request::builder()
        .uri("/v0.2/events?after=0&types=%20deployment.deployed%20,%20deployment.removed%20")
        .header("Accept", "text/event-stream")
        .body(Body::empty())
        .unwrap();

    let (status, body) = fixture.request_sse(req, Duration::from_millis(200)).await;
    assert_eq!(status, StatusCode::OK);

    assert!(
        body.contains("event: deployment.deployed"),
        "deployed should match after trim, body: {body}"
    );
    assert!(
        body.contains("event: deployment.removed"),
        "removed should match after trim, body: {body}"
    );
}
