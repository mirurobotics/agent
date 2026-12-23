// internal crates
use super::*;
use miru_daemon::filesys::File;
use miru_daemon::s3::errors::{
    is_not_found, is_precondition_failed, map_body_io_err, map_body_read_err, map_sdk_err,
    missing_response_field,
};

// external crates
use aws_sdk_s3::config::http::HttpResponse;
use aws_sdk_s3::error::{ConnectorError, ErrorMetadata, SdkError};
use aws_sdk_s3::primitives::ByteStreamError;
use aws_smithy_types::body::SdkBody;

// A stand-in service error `E` for the mapper's generic parameter. The
// timeout/construction/dispatch branches never inspect it.
#[derive(Debug, thiserror::Error)]
#[error("dummy service error")]
struct DummyErr;

#[test]
fn timeout_maps_to_connection_err() {
    let err: SdkError<DummyErr> =
        SdkError::timeout_error(Box::<dyn std::error::Error + Send + Sync>::from("slow"));
    let mapped = map_sdk_err("get_object", &object(), err);
    assert!(matches!(mapped, S3Err::ConnectionErr(_)));
    assert!(mapped.is_network_conn_err());
}

#[test]
fn dispatch_failure_maps_to_connection_err() {
    let err: SdkError<DummyErr> =
        SdkError::dispatch_failure(ConnectorError::io(
            Box::<dyn std::error::Error + Send + Sync>::from("socket hangup"),
        ));
    let mapped = map_sdk_err("get_object", &object(), err);
    assert!(matches!(mapped, S3Err::ConnectionErr(_)));
    assert!(mapped.is_network_conn_err());
}

#[test]
fn body_dispatch_failure_maps_to_local_io_err() {
    let source: Box<dyn std::error::Error + Send + Sync> = "file ended".into();
    let err: SdkError<DummyErr> = SdkError::dispatch_failure(ConnectorError::user(source));
    let mapped = map_sdk_err("upload_part", &object(), err);
    assert!(matches!(mapped, S3Err::LocalIoErr(_)));
    assert!(!mapped.is_network_conn_err());
}

#[test]
fn response_error_maps_to_request_failed_with_status() {
    let err: SdkError<DummyErr> = SdkError::response_error(
        Box::<dyn std::error::Error + Send + Sync>::from("unparseable"),
        raw_response(500),
    );
    let mapped = map_sdk_err("get_object", &object(), err);
    match mapped {
        S3Err::RequestFailedErr(err) => assert_eq!(err.status, Some(500)),
        other => panic!("expected RequestFailedErr, got {other:?}"),
    }
}

#[test]
fn service_error_maps_to_request_failed_with_status() {
    let err: SdkError<DummyErr> = SdkError::service_error(DummyErr, raw_response(403));
    let mapped = map_sdk_err("head_object", &object(), err);
    match mapped {
        S3Err::RequestFailedErr(err) => assert_eq!(err.status, Some(403)),
        other => panic!("expected RequestFailedErr, got {other:?}"),
    }
}

#[test]
fn service_error_keeps_message_and_details() {
    let msg = service_error_msg(
        "<Error><Code>AccessDenied</Code><Message>Access denied.</Message>\
         <Details>sa@p.iam.gserviceaccount.com lacks storage.objects.create</Details></Error>",
    );
    assert_eq!(
        msg,
        "dummy service error: Access denied. \
         sa@p.iam.gserviceaccount.com lacks storage.objects.create"
    );
}

#[test]
fn service_error_leaves_out_the_rest_of_the_body() {
    let msg = service_error_msg(
        "<Error><Code>SignatureDoesNotMatch</Code><Message>Signature mismatch.</Message>\
         <CanonicalRequest>x-amz-security-token:secret-session-token</CanonicalRequest></Error>",
    );
    assert_eq!(msg, "dummy service error: Signature mismatch.");

    let msg = service_error_msg("<html><body>proxy login</body></html>");
    assert_eq!(msg, "dummy service error");
}

// note: the `other` non-exhaustive fallback arm is genuinely uncoverable in a
// test: `SdkError` is `#[non_exhaustive]`, so a hypothetical future variant
// cannot be instantiated from outside the smithy crate. There is no public
// constructor for it, so the arm exists only to keep the match exhaustive
// against future SDK versions.
#[test]
fn construction_failure_is_request_failed_no_status() {
    let err: SdkError<DummyErr> =
        SdkError::construction_failure(Box::<dyn std::error::Error + Send + Sync>::from("bad"));
    let mapped = map_sdk_err("put_object", &object(), err);
    match mapped {
        S3Err::RequestFailedErr(err) => assert!(err.status.is_none()),
        other => panic!("expected RequestFailedErr, got {other:?}"),
    }
}

#[test]
fn is_not_found_detects_404_and_ignores_no_response() {
    let not_found: SdkError<DummyErr> = SdkError::response_error(
        Box::<dyn std::error::Error + Send + Sync>::from("nf"),
        raw_response(404),
    );
    assert!(is_not_found(&not_found));

    let timeout: SdkError<DummyErr> =
        SdkError::timeout_error(Box::<dyn std::error::Error + Send + Sync>::from("slow"));
    assert!(!is_not_found(&timeout));
}

#[test]
fn is_precondition_failed_detects_412_without_code() {
    let unparseable: SdkError<ErrorMetadata> = SdkError::response_error(
        Box::<dyn std::error::Error + Send + Sync>::from("unparseable"),
        raw_response(412),
    );
    assert!(is_precondition_failed(&unparseable));

    let timeout: SdkError<ErrorMetadata> =
        SdkError::timeout_error(Box::<dyn std::error::Error + Send + Sync>::from("slow"));
    assert!(!is_precondition_failed(&timeout));
}

#[test]
fn missing_response_field_maps_to_invalid_response() {
    let mapped = missing_response_field("create_multipart_upload", &object(), "an upload id");
    assert!(matches!(mapped, S3Err::InvalidResponseErr(_)));
    assert_eq!(mapped.http_status().as_u16(), 500);
    assert!(mapped.to_string().contains("an upload id"));
}

fn service_error_msg(body: &str) -> String {
    let err: SdkError<DummyErr> =
        SdkError::service_error(DummyErr, raw_response_with_body(403, body));
    match map_sdk_err("put_object", &object(), err) {
        S3Err::RequestFailedErr(err) => err.msg,
        other => panic!("expected RequestFailedErr, got {other:?}"),
    }
}

// Builds a raw smithy HTTP response carrying `status` with an empty body, as
// the SDK attaches to `ResponseError`/`ServiceError` variants. Goes through
// the `http` crate so we reuse the `TryFrom<http::Response>` conversion the
// SDK itself uses.
fn raw_response(status: u16) -> HttpResponse {
    raw_response_with_body(status, "")
}

fn raw_response_with_body(status: u16, body: &str) -> HttpResponse {
    let http = http::Response::builder()
        .status(status)
        .body(SdkBody::from(body.to_string()))
        .unwrap();
    HttpResponse::try_from(http).unwrap()
}

mod body_mappers {
    use super::*;

    #[test]
    fn map_body_io_err_maps_to_local_io_err() {
        let err = std::io::Error::other("no space left on device");
        let file = File::new("/data/out.bin");
        let file_path = file.to_string();
        let mapped = map_body_io_err("get_object", &object(), &file, err);
        assert!(matches!(mapped, S3Err::LocalIoErr(_)));
        assert!(!mapped.is_network_conn_err());
        assert_eq!(mapped.http_status().as_u16(), 500);
        let msg = mapped.to_string();
        assert!(msg.contains("s3://bucket/key"));
        assert!(msg.contains(&file_path));
        assert!(msg.contains("no space left on device"));
    }

    #[test]
    fn map_body_read_err_maps_to_connection_err() {
        let err = ByteStreamError::from(std::io::Error::other("connection reset"));
        let mapped = map_body_read_err("get_object", &object(), &err);
        assert!(matches!(mapped, S3Err::ConnectionErr(_)));
        assert!(mapped.is_network_conn_err());
        assert!(mapped.to_string().contains("connection error"));
    }
}
