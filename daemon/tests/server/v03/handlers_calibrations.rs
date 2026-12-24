// internal crates
use super::*;

const URI: &str = "/v0.3/calibrations";
const INVALIDATE_URI: &str = "/v0.3/calibrations/latest/invalidate";

#[tokio::test]
async fn list_latest_returns_200_with_matching_calibrations() {
    let fixture = Fixture::new("handler_list_latest_calibrations").await;
    let created = report(&fixture).await;
    let leg = json!({
        "component": "leg",
        "content": { "format": "yaml", "data": "offset: 2\n" },
    });
    let Reply { status, .. } = fixture.post_json(URI, leg.to_string()).await;
    assert_eq!(status, StatusCode::OK);

    let uri = "/v0.3/calibrations/latest?component=arm-left,hand";
    let Reply { status, bytes, .. } = fixture.get(uri).await;
    assert_eq!(status, StatusCode::OK);

    let actual: openapi::LatestCalibrationsResponse = serde_json::from_slice(&bytes).unwrap();
    let ids: Vec<_> = actual
        .calibrations
        .iter()
        .map(|calibration| calibration.report_id)
        .collect();
    assert_eq!(ids, [created.report_id]);
}

#[tokio::test]
async fn list_latest_returns_200_with_invalidated_at() {
    let fixture = Fixture::new("handler_list_latest_calibrations_invalidated").await;
    let created = report(&fixture).await;
    let invalidated_at = fixed_time();
    fixture
        .state
        .latest_cals
        .invalidate(created.report_id, invalidated_at)
        .await
        .unwrap();

    let Reply { status, bytes, .. } = fixture.get("/v0.3/calibrations/latest").await;
    assert_eq!(status, StatusCode::OK);

    let actual: openapi::LatestCalibrationsResponse = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual.calibrations.len(), 1);
    assert_eq!(
        actual.calibrations[0].invalidated_at,
        Some(invalidated_at.to_rfc3339())
    );
}

#[tokio::test]
async fn list_latest_returns_422_for_a_repeated_filter() {
    let fixture = Fixture::new("handler_list_latest_calibrations_repeated").await;

    let uri = "/v0.3/calibrations/latest?component=a&component=b";
    let Reply { status, bytes, .. } = fixture.get(uri).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error_code(&bytes), "invalid_request");
}

#[tokio::test]
async fn list_latest_returns_422_for_a_role_or_aspect() {
    let fixture = Fixture::new("handler_list_latest_calibrations_role_or_aspect").await;

    for field in ["role", "aspect"] {
        let uri = format!("/v0.3/calibrations/latest?component=arm&{field}=left");
        let Reply { status, bytes, .. } = fixture.get(&uri).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{field}");
        assert_eq!(error_code(&bytes), "invalid_request", "{field}");
    }
}

#[tokio::test]
async fn invalidate_latest_returns_200_with_the_calibration() {
    let fixture = Fixture::new("handler_invalidate_latest_calibration").await;
    let created = report(&fixture).await;
    let body = json!({
        "component": "arm-left",
        "report_id": created.report_id,
        "reason": "power cycle",
    });

    let before = Utc::now();
    let Reply { status, bytes, .. } = fixture.post_json(INVALIDATE_URI, body.to_string()).await;
    let after = Utc::now();
    assert_eq!(status, StatusCode::OK);

    let actual: openapi::Calibration = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(actual.report_id, created.report_id);
    let invalidated_at = actual.invalidated_at.unwrap();
    let invalidated_at = DateTime::parse_from_rfc3339(&invalidated_at).unwrap();
    assert!(
        (before..=after).contains(&invalidated_at),
        "{invalidated_at}"
    );
}

#[tokio::test]
async fn invalidate_latest_returns_404_when_nothing_matches() {
    let fixture = Fixture::new("handler_invalidate_latest_calibration_404").await;
    report(&fixture).await;
    let unknown_component = json!({ "component": "leg", "reason": "power cycle" });
    let other_report = json!({
        "component": "arm-left",
        "report_id": "00000000-0000-0000-0000-000000000000",
        "reason": "power cycle",
    });

    for body in [unknown_component, other_report] {
        let Reply { status, bytes, .. } = fixture.post_json(INVALIDATE_URI, body.to_string()).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
        assert_eq!(error_code(&bytes), "resource_not_found", "{body}");
    }
}

#[tokio::test]
async fn invalidate_latest_returns_422_without_a_reason() {
    let fixture = Fixture::new("handler_invalidate_latest_calibration_422").await;
    report(&fixture).await;
    let blank = json!({ "component": "arm-left", "reason": " " });
    let missing = json!({ "component": "arm-left" });

    for body in [blank, missing] {
        let Reply { status, bytes, .. } = fixture.post_json(INVALIDATE_URI, body.to_string()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(error_code(&bytes), "invalid_request", "{body}");
    }
}

#[tokio::test]
async fn get_content_returns_200_with_the_bytes_and_headers() {
    let fixture = Fixture::new("handler_get_latest_calibration_content").await;
    let created = report(&fixture).await;
    let uri = format!("{URI}/latest/{}/content", created.report_id);

    let Reply {
        status,
        headers,
        bytes,
    } = fixture.get(&uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "application/yaml");
    let disposition = format!("inline; filename=\"{}.yaml\"", created.report_id);
    assert_eq!(headers[header::CONTENT_DISPOSITION], disposition);
    assert_eq!(bytes, b"offset: 1\n");
}

#[tokio::test]
async fn get_content_returns_404_for_a_non_uuid_report_id() {
    let fixture = Fixture::new("handler_get_latest_calibration_content_404").await;

    let uri = "/v0.3/calibrations/latest/not-a-report/content";
    let Reply { status, bytes, .. } = fixture.get(uri).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(error_code(&bytes), "resource_not_found");
}

#[tokio::test]
async fn create_returns_200_with_report_id_and_reported_at() {
    let fixture = Fixture::new("handler_create_calibration").await;

    let Reply { status, bytes, .. } = fixture.post_json(URI, request("yaml", "offset: 1\n")).await;
    assert_eq!(status, StatusCode::OK);

    let actual: openapi::CreateCalibrationResponse = serde_json::from_slice(&bytes).unwrap();
    assert!(!actual.report_id.is_nil());
    assert!(DateTime::parse_from_rfc3339(&actual.reported_at).is_ok());
}

#[tokio::test]
async fn create_accepts_1_mib_of_content_escaping_doubles() {
    let fixture = Fixture::new("handler_create_calibration_1mib").await;
    let data = "\n".repeat(1024 * 1024);

    let Reply { status, .. } = fixture.post_json(URI, request("text", &data)).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn create_returns_413_when_content_is_over_1_mib() {
    let fixture = Fixture::new("handler_create_calibration_too_large").await;
    let data = "x".repeat(1024 * 1024 + 1);

    let Reply { status, bytes, .. } = fixture.post_json(URI, request("text", &data)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(error_code(&bytes), "calibration_too_large");
}

#[tokio::test]
async fn create_returns_413_when_body_is_over_the_limit() {
    let fixture = Fixture::new("handler_create_calibration_body_too_large").await;
    let data = "x".repeat(routes::MAX_REQUEST_BYTES);

    let Reply { status, bytes, .. } = fixture.post_json(URI, request("text", &data)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(error_code(&bytes), "calibration_too_large");
}

#[tokio::test]
async fn create_returns_422_for_malformed_json() {
    let fixture = Fixture::new("handler_create_calibration_malformed").await;

    let Reply { status, bytes, .. } = fixture.post_json(URI, "{".to_string()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error_code(&bytes), "invalid_request");
}

#[tokio::test]
async fn create_returns_422_for_a_missing_required_field() {
    let fixture = Fixture::new("handler_create_calibration_missing_field").await;
    let body = json!({ "content": { "format": "json", "data": "{}" } }).to_string();

    let Reply { status, bytes, .. } = fixture.post_json(URI, body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error_code(&bytes), "invalid_request");
}

#[tokio::test]
async fn create_returns_422_for_an_unknown_format() {
    let fixture = Fixture::new("handler_create_calibration_unknown_format").await;

    let Reply { status, bytes, .. } = fixture.post_json(URI, request("toml", "a = 1")).await;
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

        let Reply { status, bytes, .. } = fixture.post_json(URI, body.to_string()).await;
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

    let Reply { status, bytes, .. } = fixture.post_json(URI, request("json", "{}")).await;
    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(error_code(&bytes), "calibration_buffer_full");
}

#[tokio::test]
async fn create_returns_507_when_the_store_is_full() {
    let options = UploaderOptions::default();
    let fixture = Fixture::with_calibration_options("handler_store_full", options, 0).await;

    let Reply { status, bytes, .. } = fixture.post_json(URI, request("json", "{}")).await;
    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(error_code(&bytes), "calibration_store_full");
}

fn error_code(bytes: &[u8]) -> String {
    let actual: openapi::ErrorResponse = serde_json::from_slice(bytes).unwrap();
    actual.error.code
}

async fn report(fixture: &Fixture) -> openapi::CreateCalibrationResponse {
    let Reply { status, bytes, .. } = fixture.post_json(URI, request("yaml", "offset: 1\n")).await;
    assert_eq!(status, StatusCode::OK);
    serde_json::from_slice(&bytes).unwrap()
}

fn request(format: &str, data: &str) -> String {
    json!({
        "component": "arm-left",
        "serial_number": "SN-1",
        "reported_by": "Ada Lovelace",
        "content": { "format": format, "data": data },
    })
    .to_string()
}
