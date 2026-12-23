// standard crates
use std::collections::HashMap;

// internal crates
use crate::s3::{
    multipart::*,
    store::tests::{
        access_denied_resp, actual_shapes, obj, precondition_failed_resp, recorded_payload, req,
        resp, resp_xml, shape, store_expecting, store_with, temp_file_with, uri,
    },
};
use crate::test_utils::filesys::files as test_files;
use miru_daemon::errors::{Code, Error};
use miru_daemon::filesys::path::PathExt;

// external crates
use aws_smithy_http_client::test_util::{ReplayEvent, StaticReplayClient};
use aws_smithy_types::body::SdkBody;

#[path = "multipart_parts_tests.rs"]
mod parts;

const BUCKET: &str = "test-bucket";

const UPLOAD_ID: &str = "test-upload-id";

async fn source_of(temp_file: &test_files::TempFile) -> Source {
    Source::open(temp_file.to_file(), &obj("big.bin"))
        .await
        .unwrap()
}

fn create_resp() -> http::Response<SdkBody> {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<InitiateMultipartUploadResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Bucket>{BUCKET}</Bucket><Key>big.bin</Key><UploadId>{UPLOAD_ID}</UploadId></InitiateMultipartUploadResult>"#
    );
    resp_xml(200, &xml)
}

fn upload_part_resp(etag: &str) -> http::Response<SdkBody> {
    http::Response::builder()
        .status(200)
        .header("ETag", etag)
        .body(SdkBody::empty())
        .unwrap()
}

fn complete_resp() -> http::Response<SdkBody> {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<CompleteMultipartUploadResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Location>https://s3.amazonaws.com/{BUCKET}/big.bin</Location><Bucket>{BUCKET}</Bucket><Key>big.bin</Key><ETag>"final-etag"</ETag></CompleteMultipartUploadResult>"#
    );
    resp_xml(200, &xml)
}

fn create_req() -> http::Request<SdkBody> {
    http::Request::builder()
        .method("POST")
        .uri(uri("big.bin?uploads"))
        .body(SdkBody::empty())
        .unwrap()
}

fn upload_part_req(number: i32) -> http::Request<SdkBody> {
    http::Request::builder()
        .method("PUT")
        .uri(uri(&format!(
            "big.bin?x-id=UploadPart&partNumber={number}&uploadId={UPLOAD_ID}"
        )))
        .body(SdkBody::empty())
        .unwrap()
}

fn complete_req() -> http::Request<SdkBody> {
    http::Request::builder()
        .method("POST")
        .uri(uri(&format!("big.bin?uploadId={UPLOAD_ID}")))
        .body(SdkBody::empty())
        .unwrap()
}

fn abort_req() -> http::Request<SdkBody> {
    http::Request::builder()
        .method("DELETE")
        .uri(uri(&format!(
            "big.bin?x-id=AbortMultipartUpload&uploadId={UPLOAD_ID}"
        )))
        .body(SdkBody::empty())
        .unwrap()
}

// Expected wire shapes for the multipart sequence. These match what the SDK
// actually emits (create/complete omit the `x-id=...` query param that the
// ReplayEvent fixtures include for matching).
fn create_shape() -> (String, String) {
    shape("POST", "big.bin?uploads")
}

fn upload_part_shape(number: i32) -> (String, String) {
    shape(
        "PUT",
        &format!("big.bin?x-id=UploadPart&partNumber={number}&uploadId={UPLOAD_ID}"),
    )
}

fn complete_shape() -> (String, String) {
    shape("POST", &format!("big.bin?uploadId={UPLOAD_ID}"))
}

fn abort_shape() -> (String, String) {
    shape(
        "DELETE",
        &format!("big.bin?x-id=AbortMultipartUpload&uploadId={UPLOAD_ID}"),
    )
}

fn assert_complete_manifest(replay: &StaticReplayClient, parts: &[(i32, &str)]) {
    let requests = replay.actual_requests().collect::<Vec<_>>();
    let body = requests
        .last()
        .unwrap()
        .body()
        .bytes()
        .expect("in-memory body");
    let manifest = std::str::from_utf8(body).unwrap();
    let mut prev = 0;
    for (number, etag) in parts {
        let offset = manifest
            .find(&format!("<PartNumber>{number}</PartNumber>"))
            .unwrap_or_else(|| panic!("part {number} not listed"));
        assert!(offset >= prev, "part {number} out of order");
        prev = offset;
        assert!(manifest.contains(etag), "part {number} missing etag {etag}");
    }
}

/// A tiny file fits one part, which still drives create, upload_part, complete and abort.
#[path = "multipart_put_tests.rs"]
pub mod put;

/// Stall protection uses the wall clock, so under paused time only time limits end these.
#[path = "multipart_stalls_tests.rs"]
pub mod stalls;

/// Uploads only the parts that have not landed, and never aborts on failure.
#[path = "multipart_resume_tests.rs"]
pub mod resume;

mod routing {
    use super::*;

    #[tokio::test]
    async fn small_file_routes_to_single_put() {
        let src = temp_file_with(b"tiny").await;
        let (store, replay) =
            store_expecting(req("PUT", "small.bin?x-id=PutObject"), resp(200, &[]));

        store
            .put(src.to_file(), &obj("small.bin"), &HashMap::new())
            .await
            .unwrap();

        assert_eq!(
            actual_shapes(&replay),
            vec![shape("PUT", "small.bin?x-id=PutObject")]
        );
    }

    #[tokio::test]
    async fn large_file_routes_to_multipart() {
        let big: Vec<u8> = (0..(PART_SIZE + 1024)).map(|i| i as u8).collect();
        let src = temp_file_with(&big).await;

        let (store, replay) = store_with(vec![
            ReplayEvent::new(create_req(), create_resp()),
            ReplayEvent::new(upload_part_req(1), upload_part_resp("\"etag-part-1\"")),
            ReplayEvent::new(upload_part_req(2), upload_part_resp("\"etag-part-2\"")),
            ReplayEvent::new(complete_req(), complete_resp()),
        ]);

        store
            .put(src.to_file(), &obj("big.bin"), &HashMap::new())
            .await
            .unwrap();

        assert_eq!(
            actual_shapes(&replay),
            vec![
                create_shape(),
                upload_part_shape(1),
                upload_part_shape(2),
                complete_shape(),
            ]
        );

        assert_complete_manifest(&replay, &[(1, "etag-part-1"), (2, "etag-part-2")]);

        let requests = replay.actual_requests().collect::<Vec<_>>();
        assert!(
            recorded_payload(requests[1]).await == big[..PART_SIZE as usize],
            "part 1 must be the first PART_SIZE bytes of the source"
        );
        assert!(
            recorded_payload(requests[2]).await == big[PART_SIZE as usize..],
            "part 2 must be the remaining bytes of the source"
        );
    }
}
