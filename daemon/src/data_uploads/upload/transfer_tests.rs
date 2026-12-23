// internal crates
use crate::data_uploads::upload::transfer::s3_config;
use crate::test_utils::{
    filesys::{files as test_files, missing_file},
    upload::{s3_credentials_json, upload_checkpoint},
};
use backend_api::models::{S3UploadCredentials, UploadCredentials};
use miru_daemon::data_uploads::upload::errors::TransferErr;
use miru_daemon::data_uploads::upload::{ObjectTransfer, SdkTransfer, UploadErr};
use miru_daemon::errors::Error as ErrorTrait;
use miru_daemon::filesys::{files, File, WriteOptions};

// external crates
use aws_smithy_http_client::test_util::{ReplayEvent, StaticReplayClient};
use aws_smithy_types::body::SdkBody;
use serde_json::{json, Value};

#[path = "transfer_gcs_tests.rs"]
mod gcs;

const S3_PUT_URI: &str = "https://s3.us-east-1.amazonaws.com/my-bucket/logs/a.log?x-id=PutObject";

const ACCESS_DENIED_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Error><Code>AccessDenied</Code><Message>Access Denied</Message><RequestId>REQ403</RequestId></Error>"#;

#[tokio::test]
async fn unknown_scheme_is_unsupported() {
    let creds = credentials("something-new", s3_credentials_json(), Value::Null);
    let err = SdkTransfer::default()
        .transfer(&creds, &upload_checkpoint(), &File::new("/data/a.log"))
        .await
        .unwrap_err();

    assert!(
        matches!(transfer_err(&err), TransferErr::UnrecognizedScheme),
        "got: {err:?}"
    );
}

#[tokio::test]
async fn s3_scheme_without_credentials_errs() {
    let creds = credentials("s3", Value::Null, Value::Null);
    let err = SdkTransfer::default()
        .transfer(&creds, &upload_checkpoint(), &File::new("/data/a.log"))
        .await
        .unwrap_err();

    assert!(
        matches!(transfer_err(&err), TransferErr::MissingS3Credentials),
        "got: {err:?}"
    );
}

#[tokio::test]
async fn s3_transfer_puts_object_to_bucket_name_and_key() {
    let replay = StaticReplayClient::new(vec![ReplayEvent::new(
        s3_req("PUT", S3_PUT_URI),
        s3_resp(200, &[]),
    )]);
    let src = temp_file_with(b"hello world").await;
    let creds = credentials("s3", s3_credentials_json(), Value::Null);

    SdkTransfer::with_http_client(replay.clone())
        .transfer(&creds, &upload_checkpoint(), src.file())
        .await
        .unwrap();

    let requests = replay.actual_requests().collect::<Vec<_>>();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method(), "PUT");
    assert_eq!(requests[0].uri().to_string(), S3_PUT_URI);
    assert_eq!(
        requests[0].headers().get("x-amz-meta-device_id"),
        Some("dvc_1")
    );
    assert!(requests[0]
        .headers()
        .get("authorization")
        .unwrap()
        .contains("Credential=AKIA_TEST/"));
    assert_eq!(
        Some("session"),
        requests[0].headers().get("x-amz-security-token")
    );
}

#[tokio::test]
async fn s3_put_failure_maps_to_executor_err() {
    let replay = StaticReplayClient::new(vec![ReplayEvent::new(
        s3_req("PUT", S3_PUT_URI),
        s3_access_denied_resp(),
    )]);
    let src = temp_file_with(b"hello world").await;
    let creds = credentials("s3", s3_credentials_json(), Value::Null);

    let err = SdkTransfer::with_http_client(replay.clone())
        .transfer(&creds, &upload_checkpoint(), src.file())
        .await
        .unwrap_err();

    assert!(matches!(err, UploadErr::ExecutorErr(_)), "got: {err:?}");
    assert!(!err.is_network_conn_err());
    assert!(!err.is_terminal());
}

#[tokio::test]
async fn s3_default_store_fails_offline_on_missing_file() {
    let creds = credentials("s3", s3_credentials_json(), Value::Null);
    let missing = missing_file();

    let err = SdkTransfer::default()
        .transfer(&creds, &upload_checkpoint(), &missing)
        .await
        .unwrap_err();

    assert!(matches!(err, UploadErr::ExecutorErr(_)), "got: {err:?}");
}

#[test]
fn s3_config_maps_credentials() {
    let creds: S3UploadCredentials = serde_json::from_value(s3_credentials_json()).unwrap();
    let cfg = s3_config(&creds);
    assert_eq!(
        (
            cfg.region.as_str(),
            cfg.creds.access_key_id.as_str(),
            cfg.creds.secret_access_key.as_str(),
            cfg.creds.session_token.as_str(),
        ),
        ("us-east-1", "AKIA_TEST", "secret", "session")
    );
}

fn credentials(scheme: &str, s3_creds: Value, gcs: Value) -> UploadCredentials {
    serde_json::from_value(json!({
        "scheme": scheme,
        "s3_credentials": s3_creds,
        "gcs_credentials": gcs,
        "expires_at": "2021-01-01T01:00:00Z"
    }))
    .unwrap()
}

fn gcs_credentials_json(access_token: &str) -> Value {
    json!({
        "scheme": "gcs",
        "access_token": access_token,
        "expires_at": "2021-01-01T01:00:00Z"
    })
}

fn s3_req(method: &str, uri: &str) -> http::Request<SdkBody> {
    http::Request::builder()
        .method(method)
        .uri(uri)
        .body(SdkBody::empty())
        .unwrap()
}

fn s3_resp(status: u16, body: &[u8]) -> http::Response<SdkBody> {
    http::Response::builder()
        .status(status)
        .header("content-length", body.len().to_string())
        .body(SdkBody::from(body.to_vec()))
        .unwrap()
}

fn s3_access_denied_resp() -> http::Response<SdkBody> {
    http::Response::builder()
        .status(403)
        .header("content-type", "application/xml")
        .body(SdkBody::from(ACCESS_DENIED_XML.to_string()))
        .unwrap()
}

async fn temp_file_with(bytes: &[u8]) -> test_files::TempFile {
    let temp_file = test_files::temp("upload-transfer-test").unwrap();
    files::write_bytes(temp_file.file(), bytes, WriteOptions::OVERWRITE_NONATOMIC)
        .await
        .unwrap();
    temp_file
}

fn transfer_err(err: &UploadErr) -> &TransferErr {
    let UploadErr::ExecutorErr(err) = err else {
        panic!("expected ExecutorErr, got: {err:?}");
    };
    err.source
        .downcast_ref::<TransferErr>()
        .unwrap_or_else(|| panic!("expected TransferErr source, got: {:?}", err.source))
}

// Preparing a saved or new multipart upload, then resuming it.
#[path = "transfer_resume_tests.rs"]
mod resume;
