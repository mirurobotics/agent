// standard crates
use std::time::Duration;

// internal crates
use crate::server::sse::{deployed, events_request, removed, Fixture};
use miru_daemon::events::hub::SpawnOptions;
use miru_daemon::events::model::EventArgs;

// external crates
use axum::body::Body;
use axum::http::{Request, StatusCode};
use chrono::Utc;
use http_body_util::BodyExt;
use tower::ServiceExt;

// ========================= CURSOR HANDLING ========================= //
mod cursor {
    use super::*;
    use device_api_v03::models as openapi;

    #[tokio::test]
    async fn malformed_after_param_returns_400() {
        let fixture = Fixture::new("sse_bad_cursor").await;

        let req = events_request("/v0.3/events?after=notanumber");

        let (status, bytes) = fixture.request(req).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let actual: openapi::ErrorResponse = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(actual.error.code, "malformed_cursor");
    }

    #[tokio::test]
    async fn malformed_last_event_id_returns_400() {
        let fixture = Fixture::new("sse_bad_lei").await;

        let req = Request::builder()
            .uri("/v0.3/events")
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

        let req = events_request("/v0.3/events?after=1");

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
            .uri("/v0.3/events?after=2")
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
            .uri("/v0.3/events")
            .header("Last-Event-ID", &b"\xff\xfe"[..])
            .body(Body::empty())
            .unwrap();

        let (status, bytes) = fixture.request(req).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let actual: openapi::ErrorResponse = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(actual.error.code, "malformed_cursor");
    }
}

// ========================= SSE STREAM ========================= //
mod stream {
    use super::*;
    use device_api_v03::models as openapi;

    #[tokio::test]
    async fn returns_200_with_sse_content() {
        let fixture = Fixture::new("sse_stream_200").await;

        fixture.event_hub().publish(deployed()).await.unwrap();

        let req = events_request("/v0.3/events?after=0");

        let (status, body) = fixture.request_sse(req, Duration::from_millis(200)).await;
        assert_eq!(status, StatusCode::OK);

        assert!(
            body.contains("id: 1"),
            "expected event id in SSE output, body: {body}"
        );
        assert!(
            body.contains("event: deployment.deployed"),
            "expected event type in SSE output, body: {body}"
        );

        let data_json = body
            .lines()
            .find(|line| line.starts_with("data: "))
            .expect("expected data: line in SSE output")
            .strip_prefix("data: ")
            .unwrap();
        let actual: openapi::Event = serde_json::from_str(data_json).unwrap_or_else(|err| {
            panic!("data payload must deserialize as device API Event: {err}\nraw: {data_json}")
        });

        let data = openapi::DeploymentDeployedEvent {
            deployment_id: "dpl-1".into(),
            release_id: "rls-1".into(),
            status: openapi::DeploymentStatus::DEPLOYMENT_STATUS_DEPLOYED,
            activity_status: openapi::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_DEPLOYED,
            error_status: openapi::DeploymentErrorStatus::DEPLOYMENT_ERROR_STATUS_NONE,
            target_status: openapi::DeploymentTargetStatus::DEPLOYMENT_TARGET_STATUS_DEPLOYED,
            deployed_at: None,
        };
        let expected = openapi::Event {
            object: openapi::event::Object::Event,
            id: 1,
            r#type: "deployment.deployed".to_string(),
            occurred_at: actual.occurred_at.clone(),
            data: serde_json::to_value(data).unwrap(),
        };
        assert_eq!(actual, expected);
    }

    #[tokio::test]
    async fn skips_events_that_fail_to_convert() {
        let fixture = Fixture::new("sse_skip_unconvertible").await;

        let unknown = EventArgs {
            event_type: "deployment.unknown".to_string(),
            occurred_at: Utc::now(),
            data: serde_json::json!({}),
        };
        fixture.event_hub().publish(unknown).await.unwrap();
        fixture.event_hub().publish(deployed()).await.unwrap();

        let req = events_request("/v0.3/events?after=0");

        let (status, body) = fixture.request_sse(req, Duration::from_millis(200)).await;
        assert_eq!(status, StatusCode::OK);

        assert!(
            !body.contains("event: deployment.unknown"),
            "expected the unknown event to be skipped, body: {body}"
        );
        assert!(body.contains("id: 2"), "expected event 2, body: {body}");
    }

    #[tokio::test]
    async fn replays_from_last_event_id_header() {
        let fixture = Fixture::new("sse_last_event_id").await;

        fixture.event_hub().publish(deployed()).await.unwrap();
        fixture.event_hub().publish(deployed()).await.unwrap();
        fixture.event_hub().publish(deployed()).await.unwrap();

        let req = Request::builder()
            .uri("/v0.3/events")
            .header("Last-Event-ID", "1")
            .body(Body::empty())
            .unwrap();

        let (status, body) = fixture.request_sse(req, Duration::from_millis(200)).await;
        assert_eq!(status, StatusCode::OK);

        assert!(
            !body.contains("\nid: 1\n"),
            "should not contain event 1, body: {body}"
        );
        assert!(body.contains("id: 2"), "expected event 2, body: {body}");
        assert!(body.contains("id: 3"), "expected event 3, body: {body}");
    }

    #[tokio::test]
    async fn no_cursor_skips_replay() {
        let fixture = Fixture::new("sse_no_cursor_no_replay").await;

        fixture.event_hub().publish(deployed()).await.unwrap();
        fixture.event_hub().publish(deployed()).await.unwrap();

        let req = events_request("/v0.3/events");

        let (status, body) = fixture.request_sse(req, Duration::from_millis(200)).await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            !body.contains("event: "),
            "fresh connection should not replay historical events, body: {body}"
        );
    }

    #[tokio::test]
    async fn empty_stream_returns_200() {
        let fixture = Fixture::new("sse_empty").await;

        let req = events_request("/v0.3/events");

        let (status, _body) = fixture.request_sse(req, Duration::from_millis(200)).await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn sends_immediate_heartbeat_when_no_event_ready() {
        let fixture = Fixture::new("sse_immediate_heartbeat").await;

        let req = events_request("/v0.3/events");

        let (status, body) = fixture.request_sse(req, Duration::from_millis(200)).await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            body.contains(": heartbeat"),
            "expected an immediate heartbeat comment on connect, body: {body}"
        );
    }

    #[tokio::test]
    async fn cursor_zero_replays_all() {
        let fixture = Fixture::new("sse_cursor_zero_all").await;

        fixture.event_hub().publish(deployed()).await.unwrap();
        fixture.event_hub().publish(deployed()).await.unwrap();
        fixture.event_hub().publish(deployed()).await.unwrap();

        let req = events_request("/v0.3/events?after=0");

        let (status, body) = fixture.request_sse(req, Duration::from_millis(200)).await;
        assert_eq!(status, StatusCode::OK);

        assert!(body.contains("id: 1"), "expected event 1, body: {body}");
        assert!(body.contains("id: 2"), "expected event 2, body: {body}");
        assert!(body.contains("id: 3"), "expected event 3, body: {body}");
    }

    #[tokio::test]
    async fn live_events_appear_after_replay() {
        let fixture = Fixture::new("sse_replay_then_live").await;

        fixture.event_hub().publish(deployed()).await.unwrap();
        fixture.event_hub().publish(deployed()).await.unwrap();

        let hub = fixture.event_hub().clone();

        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            hub.publish(removed()).await.unwrap();
        });

        let req = events_request("/v0.3/events?after=0");

        let (status, body) = fixture.request_sse(req, Duration::from_millis(300)).await;
        assert_eq!(status, StatusCode::OK);

        assert!(
            body.contains("id: 1"),
            "expected replayed event 1, body: {body}"
        );
        assert!(
            body.contains("id: 2"),
            "expected replayed event 2, body: {body}"
        );
        assert!(
            body.contains("id: 3"),
            "expected live event 3, body: {body}"
        );
        assert!(
            body.contains("event: deployment.removed"),
            "expected live event type, body: {body}"
        );
    }

    #[tokio::test]
    async fn broadcast_lag_closes_stream() {
        let opts = SpawnOptions {
            broadcast_capacity: 2,
            ..SpawnOptions::default()
        };
        let fixture = Fixture::with_hub_opts("sse_lag_close", opts).await;

        let req = events_request("/v0.3/events");

        let response = fixture.app.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        for _ in 0..10 {
            fixture.event_hub().publish(deployed()).await.unwrap();
        }

        let mut body_stream = response.into_body();
        let mut collected = Vec::new();
        let result = tokio::time::timeout(Duration::from_millis(500), async {
            while let Some(Ok(frame)) = body_stream.frame().await {
                if let Some(data) = frame.data_ref() {
                    collected.extend_from_slice(data);
                }
            }
        })
        .await;

        assert!(result.is_ok(), "stream should close on lag, not hang");
        let body = String::from_utf8(collected).unwrap_or_default();
        let event_count = body.matches("\nevent: ").count();
        assert!(
            event_count < 10,
            "stream should have closed due to lag, but got {event_count} events"
        );
    }

    #[tokio::test]
    async fn stream_closes_on_shutdown() {
        let fixture = Fixture::new("sse_stream_closes_on_shutdown").await;

        let req = events_request("/v0.3/events");
        let response = fixture.app.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        fixture.shutdown_tx.send(()).unwrap();

        let mut body = response.into_body();
        let result = tokio::time::timeout(Duration::from_millis(500), async {
            while let Some(Ok(_frame)) = body.frame().await {}
        })
        .await;

        assert!(
            result.is_ok(),
            "SSE stream should close promptly after shutdown signal, not hang until timeout"
        );
    }
}

// =========================== FILTER =========================== //
mod filter {
    use super::*;

    #[tokio::test]
    async fn filters_events_by_type() {
        let fixture = Fixture::new("sse_filter").await;

        fixture.event_hub().publish(deployed()).await.unwrap();
        fixture.event_hub().publish(removed()).await.unwrap();
        fixture.event_hub().publish(deployed()).await.unwrap();

        let req = events_request("/v0.3/events?after=0&types=deployment.deployed");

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
            .uri("/v0.3/events?after=0&types=deployment.deployed,other.type")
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

        let req = events_request("/v0.3/events?after=0&types=");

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

        let req = events_request("/v0.3/events?after=0&types=,,,");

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
            .uri("/v0.3/events?after=0&types=%20deployment.deployed%20,%20deployment.removed%20")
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
}
