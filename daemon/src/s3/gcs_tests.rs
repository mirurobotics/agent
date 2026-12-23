// standard crates
use std::collections::HashMap;

// internal crates
use crate::s3::gcs::*;
use crate::s3::store::tests::{recorded_payload, resp, resp_xml, temp_file_with};
use crate::s3::store::PART_SIZE;
use crate::s3::{Object, Options, Store};

// external crates
use aws_smithy_http_client::test_util::{ReplayEvent, StaticReplayClient};
use aws_smithy_types::body::SdkBody;

#[path = "gcs_requests_tests.rs"]
mod requests;

fn md5_of(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(Md5::digest(bytes))
}

const BUCKET: &str = "gcs-bucket";
const UPLOAD_ID: &str = "gcs-upload-1";

fn metadata() -> HashMap<String, String> {
    HashMap::from([("device_id".to_string(), "dvc_1".to_string())])
}

fn error_xml(status: u16, code: &str) -> http::Response<SdkBody> {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Error><Code>{code}</Code><Message>{code}</Message></Error>"#
    );
    resp_xml(status, &xml)
}

async fn put_small_and_big(metadata: &HashMap<String, String>) -> StaticReplayClient {
    let mut events = put_ok();
    events.extend(multipart_ok());
    let replay = StaticReplayClient::new(events);
    let store = gcs_store(&replay);
    let small = temp_file_with(b"hello world").await;
    let big = temp_file_with(&vec![3u8; PART_SIZE as usize + 1]).await;
    store
        .put(small.file().clone(), &obj("small.bin"), metadata)
        .await
        .unwrap();
    store
        .put(big.file().clone(), &obj("big.bin"), metadata)
        .await
        .unwrap();
    replay
}

fn obj(key: &str) -> Object {
    Object {
        bucket: BUCKET.to_string(),
        key: key.to_string(),
    }
}

fn gcs_store(replay: &StaticReplayClient) -> Store {
    let token = Token::new("gcs-token").unwrap();
    let http_client = SharedHttpClient::new(replay.clone());
    Store::new(Options {
        config: config(token, http_client),
        gcs: true,
    })
}

fn put_ok() -> Vec<ReplayEvent> {
    let put = req("PUT", "small.bin?x-id=PutObject");
    vec![ReplayEvent::new(put, resp(200, &[]))]
}

fn multipart_ok() -> Vec<ReplayEvent> {
    vec![
        ReplayEvent::new(req("POST", "big.bin?uploads"), create_resp()),
        ReplayEvent::new(req("PUT", "big.bin"), part_resp("\"e1\"")),
        ReplayEvent::new(req("PUT", "big.bin"), part_resp("\"e2\"")),
        ReplayEvent::new(req("POST", "big.bin"), complete_resp()),
    ]
}

fn req(method: &str, path_and_query: &str) -> http::Request<SdkBody> {
    http::Request::builder()
        .method(method)
        .uri(uri(path_and_query))
        .body(SdkBody::empty())
        .unwrap()
}

fn uri(path_and_query: &str) -> String {
    format!("{ENDPOINT}/{BUCKET}/{path_and_query}")
}

fn create_resp() -> http::Response<SdkBody> {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<InitiateMultipartUploadResult><Bucket>{BUCKET}</Bucket><Key>big.bin</Key><UploadId>{UPLOAD_ID}</UploadId></InitiateMultipartUploadResult>"#
    );
    resp_xml(200, &xml)
}

fn part_resp(etag: &str) -> http::Response<SdkBody> {
    http::Response::builder()
        .status(200)
        .header("ETag", etag)
        .header("content-length", "0")
        .body(SdkBody::empty())
        .unwrap()
}

fn complete_resp() -> http::Response<SdkBody> {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<CompleteMultipartUploadResult><Bucket>{BUCKET}</Bucket><Key>big.bin</Key><ETag>"final"</ETag></CompleteMultipartUploadResult>"#
    );
    resp_xml(200, &xml)
}

mod token {
    use super::*;

    #[test]
    fn token_rejects_empty_and_unprintable() {
        assert!(Token::new("bad\ntoken").is_none());
        assert!(Token::new("").is_none());
        assert!(Token::new("ya29.a0-_~+/=").is_some());
    }

    #[test]
    fn token_debug_redacts() {
        let token = Token::new("secret-token").unwrap();
        assert!(!format!("{token:?}").contains("secret-token"));
        let interceptor = GcsInterceptor { token };
        assert!(!format!("{interceptor:?}").contains("secret-token"));
    }
}

mod config {
    use super::*;

    #[tokio::test]
    async fn requests_go_to_gcs_without_sigv4_or_sdk_checksums() {
        let replay = StaticReplayClient::new(put_ok());
        let bytes = vec![7u8; 64 * 1024];
        let src = temp_file_with(&bytes).await;

        gcs_store(&replay)
            .put(src.file().clone(), &obj("small.bin"), &HashMap::new())
            .await
            .unwrap();

        let requests = replay.actual_requests().collect::<Vec<_>>();
        assert_eq!(requests.len(), 1);
        assert_eq!(
            requests[0].uri().to_string(),
            uri("small.bin?x-id=PutObject")
        );
        let headers = requests[0].headers();
        assert_eq!(headers.get("x-amz-date"), None, "SigV4 header sent to GCS");
        assert_eq!(
            headers.get("content-encoding"),
            None,
            "chunked encoding sent to GCS"
        );
        assert!(
            !headers
                .iter()
                .any(|(name, _)| name.starts_with("x-amz-checksum")),
            "SDK checksum header sent to GCS"
        );
        assert_eq!(headers.get("content-length"), Some("65536"));
        assert_eq!(recorded_payload(requests[0]).await, bytes);
    }
}

mod content_md5 {
    use super::*;

    #[tokio::test]
    async fn content_md5_is_base64_digest() {
        let empty = content_md5(ByteStream::from_static(b"")).await;
        assert_eq!(empty.unwrap(), "1B2M2Y8AsgTpgAmY7PhCfg==");
        let hello = content_md5(ByteStream::from_static(b"hello world")).await;
        assert_eq!(hello.unwrap(), "XrY7u+Ae7tCTyyK7j1rNww==");
    }

    #[tokio::test]
    async fn put_singlepart_sends_md5() {
        let replay = StaticReplayClient::new(put_ok());
        let bytes = vec![7u8; 64 * 1024];
        let src = temp_file_with(&bytes).await;

        gcs_store(&replay)
            .put(src.file().clone(), &obj("small.bin"), &HashMap::new())
            .await
            .unwrap();

        let requests = replay.actual_requests().collect::<Vec<_>>();
        assert_eq!(
            requests[0].headers().get("content-md5"),
            Some(md5_of(&bytes).as_str())
        );
    }

    #[tokio::test]
    async fn put_multipart_sends_md5_per_part() {
        let replay = StaticReplayClient::new(multipart_ok());
        let bytes: Vec<u8> = (0..PART_SIZE + 1024).map(|i| (i % 251) as u8).collect();
        let src = temp_file_with(&bytes).await;

        gcs_store(&replay)
            .put(src.file().clone(), &obj("big.bin"), &HashMap::new())
            .await
            .unwrap();

        let requests = replay.actual_requests().collect::<Vec<_>>();
        assert_eq!(requests.len(), 4);
        let split = PART_SIZE as usize;
        for (part, slice) in [
            (&requests[1], &bytes[..split]),
            (&requests[2], &bytes[split..]),
        ] {
            assert_eq!(
                part.headers().get("content-md5"),
                Some(md5_of(slice).as_str())
            );
            let len = slice.len().to_string();
            assert_eq!(part.headers().get("content-length"), Some(len.as_str()));
            assert_eq!(recorded_payload(part).await, slice);
        }
    }
}
