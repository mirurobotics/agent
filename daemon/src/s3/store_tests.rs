// standard crates
use std::collections::HashMap;
use std::time::Duration;

// internal crates
use crate::test_utils::{
    error_harnesses::{assert_error, Expected},
    filesys::{files as test_files, missing_file},
};
use miru_daemon::errors::{Code, Error, HTTPCode};
use miru_daemon::filesys::file::File;
use miru_daemon::filesys::path::PathExt;
use miru_daemon::filesys::{files, FileSysErr, WriteOptions};
use miru_daemon::s3::{aws, sdk, Config, Credentials, Object, Options, S3Err, Source, Store};

// external crates
use aws_sdk_s3::config::retry::RetryConfig;
use aws_sdk_s3::config::{SharedHttpClient, StalledStreamProtectionConfig};
use aws_smithy_http_client::test_util::{NeverClient, ReplayEvent, StaticReplayClient};
use aws_smithy_runtime_api::client::http::{
    HttpClient, HttpConnector, HttpConnectorFuture, HttpConnectorSettings, SharedHttpConnector,
};
use aws_smithy_runtime_api::client::orchestrator::{HttpRequest, HttpResponse};
use aws_smithy_runtime_api::client::result::ConnectorError;
use aws_smithy_runtime_api::client::runtime_components::RuntimeComponents;
use aws_smithy_types::body::SdkBody;
use http_body_util::BodyExt;
use tokio::time::Instant;

#[path = "store_delete_and_exists_tests.rs"]
mod delete_and_exists;

const REGION: &str = "us-east-1";
const BUCKET: &str = "test-bucket";

// Headers that vary per request (signing, timestamps, user agent) and must be
// excluded from request matching.
const IGNORED_HEADERS: &[&str] = &[
    "authorization",
    "x-amz-date",
    "x-amz-content-sha256",
    "x-amz-user-agent",
    "user-agent",
    "x-amz-security-token",
    "amz-sdk-request",
    "amz-sdk-invocation-id",
    "content-type",
    "content-length",
];

pub(crate) fn obj(key: &str) -> Object {
    Object {
        bucket: BUCKET.to_string(),
        key: key.to_string(),
    }
}

pub(crate) async fn temp_file_with(bytes: &[u8]) -> test_files::TempFile {
    let temp_file = test_files::temp("s3-test").unwrap();
    files::write_bytes(temp_file.file(), bytes, WriteOptions::OVERWRITE_NONATOMIC)
        .await
        .unwrap();
    temp_file
}

pub(crate) fn req(method: &str, path_and_query: &str) -> http::Request<SdkBody> {
    http::Request::builder()
        .method(method)
        .uri(uri(path_and_query))
        .body(SdkBody::empty())
        .unwrap()
}

pub(crate) fn resp(status: u16, body: &[u8]) -> http::Response<SdkBody> {
    http::Response::builder()
        .status(status)
        .header("content-length", body.len().to_string())
        .body(SdkBody::from(body.to_vec()))
        .unwrap()
}

const ACCESS_DENIED_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Error><Code>AccessDenied</Code><Message>Access Denied</Message><RequestId>REQ403</RequestId></Error>"#;

pub(crate) fn access_denied_resp() -> http::Response<SdkBody> {
    resp_xml(403, ACCESS_DENIED_XML)
}

pub(crate) const PRECONDITION_FAILED_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Error><Code>PreconditionFailed</Code><Message>At least one of the pre-conditions you specified did not hold</Message><Condition>If-None-Match</Condition></Error>"#;

pub(crate) fn precondition_failed_resp() -> http::Response<SdkBody> {
    resp_xml(412, PRECONDITION_FAILED_XML)
}

pub(crate) fn resp_xml(status: u16, xml: &str) -> http::Response<SdkBody> {
    http::Response::builder()
        .status(status)
        .header("content-type", "application/xml")
        .body(SdkBody::from(xml.to_string()))
        .unwrap()
}

pub(crate) fn store_expecting(
    request: http::Request<SdkBody>,
    response: http::Response<SdkBody>,
) -> (Store, StaticReplayClient) {
    store_with(vec![ReplayEvent::new(request, response)])
}

pub(crate) fn store_with(events: Vec<ReplayEvent>) -> (Store, StaticReplayClient) {
    let replay = StaticReplayClient::new(events);
    (store_on(replay.clone()), replay)
}

pub(crate) fn store_on(client: impl HttpClient + 'static) -> Store {
    let config = aws::config(test_config(), SharedHttpClient::new(client), true);
    Store::new(Options { config, gcs: false })
}

fn test_config() -> Config {
    Config {
        region: REGION.to_string(),
        creds: test_credentials(),
    }
}

fn test_credentials() -> Credentials {
    Credentials {
        access_key_id: "access-key".to_string(),
        secret_access_key: "secret-key".to_string(),
        session_token: "session-token".to_string(),
    }
}

pub(crate) fn shape(method: &str, path_and_query: &str) -> (String, String) {
    (method.to_string(), uri(path_and_query))
}

pub(crate) fn uri(path_and_query: &str) -> String {
    format!("https://s3.{REGION}.amazonaws.com/{BUCKET}/{path_and_query}")
}

pub(crate) fn actual_shapes(replay: &StaticReplayClient) -> Vec<(String, String)> {
    replay
        .actual_requests()
        .map(|request| (request.method().to_string(), request.uri().to_string()))
        .collect()
}

pub(crate) async fn recorded_payload(request: &HttpRequest) -> Vec<u8> {
    let wire = request
        .body()
        .try_clone()
        .expect("request bodies are retryable")
        .collect()
        .await
        .expect("recorded body replays")
        .to_bytes();
    let aws_chunked = request
        .headers()
        .get("content-encoding")
        .is_some_and(|encoding| encoding.contains("aws-chunked"));
    if !aws_chunked {
        return wire.to_vec();
    }
    decode_aws_chunked(&wire)
}

fn decode_aws_chunked(wire: &[u8]) -> Vec<u8> {
    let mut payload = Vec::new();
    let mut rest = wire;
    loop {
        let header_end = rest
            .windows(2)
            .position(|window| window == b"\r\n")
            .expect("chunk header");
        let header = std::str::from_utf8(&rest[..header_end]).unwrap();
        let size_hex = header.split(';').next().unwrap_or_default();
        let size = usize::from_str_radix(size_hex, 16).unwrap();
        if size == 0 {
            return payload;
        }
        let data = &rest[header_end + 2..];
        payload.extend_from_slice(&data[..size]);
        rest = &data[size + 2..];
    }
}

pub mod construction {
    use super::*;

    #[tokio::test]
    async fn new_builds_without_network() {
        let cfg = Config {
            creds: Credentials {
                access_key_id: "AKIA_TEST".to_string(),
                secret_access_key: "secret".to_string(),
                session_token: "session".to_string(),
            },
            region: "us-west-2".to_string(),
        };
        let config = aws::config(cfg, sdk::http_client(), false);
        let _store = Store::new(Options { config, gcs: false });
    }
}

#[path = "store_put_tests.rs"]
mod put;

#[path = "store_get_tests.rs"]
mod get;
