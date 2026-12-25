// standard crates
use std::sync::Arc;

// internal crates
use crate::test_utils::{
    filesys::{dirs as test_dirs, files as test_files},
    http_client::{Call, MockClient},
    upload::{make_job, pending_response, token_manager},
};
use miru_daemon::data_uploads::upload::{
    LiveExecutor, PrepareOutcome, SdkTransfer, UploadExecutor,
};

// external crates
use aws_smithy_http_client::test_util::{ReplayEvent, StaticReplayClient};
use aws_smithy_types::body::SdkBody;

const S3_PUT_URI: &str =
    "https://s3.us-east-1.amazonaws.com/my-bucket/logs/a.log?x-id=PutObject";

#[tokio::test]
async fn end_to_end_with_sdk_transfer_over_replayed_s3() {
    let replay = replayed_put();
    let client = Arc::new(MockClient::default());
    client.set_create_upload(|| Ok(pending_response()));
    let dir = test_dirs::temp("upload-executor-test").unwrap();
    let mut job = make_job("a.log");
    job.file = dir.file("a.log");
    test_files::seed(&job.file, "hello world").await;
    let executor = LiveExecutor::new(
        client.clone(),
        token_manager(),
        SdkTransfer::with_http_client(replay.clone()),
    );

    let PrepareOutcome::Ready(prepared) = executor.prepare(&job).await.unwrap() else {
        panic!("expected a new upload");
    };
    executor.upload(&job, &prepared).await.unwrap();

    let requests = replay.actual_requests().collect::<Vec<_>>();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method(), "PUT");
    assert_eq!(requests[0].uri().to_string(), S3_PUT_URI);
    assert_eq!(
        requests[0].headers().get("x-amz-meta-device_id"),
        Some("dvc_1")
    );
    assert_eq!(client.call_count(Call::ConfirmUpload), 1);
}

fn replayed_put() -> StaticReplayClient {
    StaticReplayClient::new(vec![ReplayEvent::new(
        http::Request::builder()
            .method("PUT")
            .uri(S3_PUT_URI)
            .body(SdkBody::empty())
            .unwrap(),
        http::Response::builder()
            .status(200)
            .header("content-length", "0")
            .body(SdkBody::empty())
            .unwrap(),
    )])
}
