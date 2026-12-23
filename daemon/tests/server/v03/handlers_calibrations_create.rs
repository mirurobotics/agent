// internal crates
use super::*;

#[tokio::test]
async fn create_returns_200_with_report_id_and_reported_at() {
    let fixture = Fixture::new("handler_create_calibration").await;

    let (status, bytes) = fixture.post_json(URI, request("yaml", "offset: 1\n")).await;
    assert_eq!(status, StatusCode::OK);

    let actual: openapi::CreateCalibrationResponse = serde_json::from_slice(&bytes).unwrap();
    assert!(!actual.report_id.is_nil());
    assert!(DateTime::parse_from_rfc3339(&actual.reported_at).is_ok());
}

#[tokio::test]
async fn create_accepts_1_mib_of_content_escaping_doubles() {
    let fixture = Fixture::new("handler_create_calibration_1mib").await;
    let data = "\n".repeat(1024 * 1024);

    let (status, _) = fixture.post_json(URI, request("text", &data)).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn create_returns_413_when_content_is_over_1_mib() {
    let fixture = Fixture::new("handler_create_calibration_too_large").await;
    let data = "x".repeat(1024 * 1024 + 1);

    let (status, bytes) = fixture.post_json(URI, request("text", &data)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(error_code(&bytes), "calibration_too_large");
}

#[tokio::test]
async fn create_returns_413_when_body_is_over_the_limit() {
    let fixture = Fixture::new("handler_create_calibration_body_too_large").await;
    let data = "x".repeat(routes::MAX_REQUEST_BYTES);

    let (status, bytes) = fixture.post_json(URI, request("text", &data)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(error_code(&bytes), "calibration_too_large");
}

#[tokio::test]
async fn create_returns_422_for_malformed_json() {
    let fixture = Fixture::new("handler_create_calibration_malformed").await;

    let (status, bytes) = fixture.post_json(URI, "{".to_string()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error_code(&bytes), "invalid_request");
}

#[tokio::test]
async fn create_returns_422_for_a_missing_required_field() {
    let fixture = Fixture::new("handler_create_calibration_missing_field").await;
    let body = json!({ "content": { "format": "json", "data": "{}" } }).to_string();

    let (status, bytes) = fixture.post_json(URI, body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error_code(&bytes), "invalid_request");
}

#[tokio::test]
async fn create_returns_422_for_an_unknown_format() {
    let fixture = Fixture::new("handler_create_calibration_unknown_format").await;

    let (status, bytes) = fixture.post_json(URI, request("toml", "a = 1")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error_code(&bytes), "invalid_request");
}

#[tokio::test]
async fn create_returns_422_for_a_role_or_aspect() {
    let fixture = Fixture::new("handler_create_calibration_role_or_aspect").await;

    for field in ["role", "aspect"] {
        let mut body = json!({
            "component": "arm",
            "content": { "format": "json", "data": "{}" },
        });
        body[field] = json!("left");

        let (status, bytes) = fixture.post_json(URI, body.to_string()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{field}");
        assert_eq!(error_code(&bytes), "invalid_request", "{field}");
    }
}

#[tokio::test]
async fn create_returns_507_when_the_buffer_is_full() {
    let options = UploaderOptions {
        capacity: 0,
        ..UploaderOptions::default()
    };
    let name = "handler_calibration_full";
    let capacity = latest::DEFAULT_CAPACITY;
    let fixture = Fixture::with_calibration_options(name, options, capacity).await;

    let (status, bytes) = fixture.post_json(URI, request("json", "{}")).await;
    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(error_code(&bytes), "calibration_buffer_full");
}

#[tokio::test]
async fn create_returns_507_when_the_store_is_full() {
    let options = UploaderOptions::default();
    let fixture = Fixture::with_calibration_options("handler_store_full", options, 0).await;

    let (status, bytes) = fixture.post_json(URI, request("json", "{}")).await;
    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(error_code(&bytes), "calibration_store_full");
}
