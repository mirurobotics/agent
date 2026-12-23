// internal crates
use super::*;

#[test]
fn display_with_error() {
    let err = RequestFailed {
        request: meta(),
        status: reqwest::StatusCode::NOT_FOUND,
        error: Some(make_error_response("not_found", "resource not found")),
        trace: trace(),
    };
    let display = format!("{err}");
    assert!(display.contains("404"));
    assert!(display.contains("resource not found"));
}

#[test]
fn display_without_error() {
    let err = RequestFailed {
        request: meta(),
        status: reqwest::StatusCode::INTERNAL_SERVER_ERROR,
        error: None,
        trace: trace(),
    };
    let display = format!("{err}");
    assert!(display.contains("500"));
    assert!(display.contains("unknown miru server error"));
}

// Covers the `error: Some(..)` branch of code()/params() and the http_status
// passthrough: BackendError code, the response params serialized to `{}`, and
// the set status.
#[test]
fn trait_surface_with_error() {
    let err = RequestFailed {
        request: meta(),
        status: reqwest::StatusCode::NOT_FOUND,
        error: Some(make_error_response("not_found", "msg")),
        trace: trace(),
    };
    assert_error(
        &err,
        Expected::new(
            Code::BackendError("not_found".to_string()),
            reqwest::StatusCode::NOT_FOUND,
        )
        .with_params(serde_json::json!({})),
    );
}

// A 404 without an error body keeps the HTTP status and uses the same code as
// every other body-less failure. The backend's own not-found code arrives only
// in an error JSON body.
#[test]
fn not_found_without_error_is_internal() {
    let err = RequestFailed {
        request: meta(),
        status: reqwest::StatusCode::NOT_FOUND,
        error: None,
        trace: trace(),
    };
    assert_error(
        &err,
        Expected::new(Code::InternalServerError, reqwest::StatusCode::NOT_FOUND),
    );
}

// Covers the `error: None` branch of code()/params() and the http_status
// passthrough with a distinct status: InternalServerError code, no params.
#[test]
fn trait_surface_without_error() {
    let err = RequestFailed {
        request: meta(),
        status: reqwest::StatusCode::BAD_REQUEST,
        error: None,
        trace: trace(),
    };
    assert_error(
        &err,
        Expected::new(Code::InternalServerError, reqwest::StatusCode::BAD_REQUEST),
    );
}

#[test]
fn is_terminal_classification_by_status() {
    let cases = [
        (400u16, true),
        (403, true),
        (404, true),
        (409, true),
        (422, true),
        (401, false),
        (408, false),
        (429, false),
        (500, false),
        (502, false),
        (503, false),
    ];
    for (status, expected) in cases {
        let err = RequestFailed {
            request: meta(),
            status: reqwest::StatusCode::from_u16(status).unwrap(),
            error: None,
            trace: trace(),
        };
        assert_eq!(err.is_terminal(), expected, "status {status}");
    }
}

fn make_error_response(code: &str, message: &str) -> ErrorResponse {
    ErrorResponse::new(ApiError::new(
        code.to_string(),
        std::collections::HashMap::new(),
        message.to_string(),
    ))
}
