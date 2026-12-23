// internal crates
use super::*;

// A new upload is prepared without transferring anything, so the actor can
// save it before the transfer starts.
#[tokio::test]
async fn new_upload_is_prepared_before_the_transfer() {
    let client = Arc::new(MockClient::default());
    client.set_create_upload(|| Ok(pending_response()));
    let transfer = MockObjectTransfer::new();
    let executor = LiveExecutor::new(client.clone(), token_manager(), transfer.clone());

    let prepared = executor.prepare(&make_job("a.log")).await.unwrap();

    assert_eq!(prepared, ready(upload_checkpoint()));
    assert_eq!(calls(&client), vec![Call::CreateUpload]);
    assert!(transfer.recorded_calls().is_empty());
}

// The prepared checkpoint carries the multipart upload the transfer started,
// so the actor saves it before any part is sent.
#[tokio::test]
async fn prepared_checkpoint_carries_the_multipart_upload() {
    let client = Arc::new(MockClient::default());
    client.set_create_upload(|| Ok(pending_response()));
    let transfer = MockObjectTransfer::new();
    transfer.set_multipart(upload_mid_transfer().multipart.unwrap());
    let executor = LiveExecutor::new(client.clone(), token_manager(), transfer.clone());

    let prepared = executor.prepare(&make_job("a.log")).await.unwrap();

    assert_eq!(prepared, ready(upload_mid_transfer()));
}

// Failing to prepare the multipart upload doesn't fail the attempt: the
// checkpoint keeps its saved multipart upload, which the transfer checks again.
#[tokio::test]
async fn multipart_failure_keeps_the_saved_multipart_upload() {
    let client = Arc::new(MockClient::default());
    client.set_vend_upload_credentials(|| Ok(s3_credentials()));
    let transfer = MockObjectTransfer::new();
    transfer.fail_multipart();
    let executor = LiveExecutor::new(client.clone(), token_manager(), transfer.clone());

    let prepared = executor
        .prepare(&job_with(upload_mid_transfer()))
        .await
        .unwrap();

    assert_eq!(prepared, ready(upload_mid_transfer()));
}

// A retry gets fresh credentials for the saved upload instead of creating a
// new one, and hands its multipart upload to the transfer.
#[tokio::test]
async fn retry_reuses_the_saved_upload() {
    let client = Arc::new(MockClient::default());
    client.set_vend_upload_credentials(|| Ok(s3_credentials()));
    let transfer = MockObjectTransfer::new();
    let executor = LiveExecutor::new(client.clone(), token_manager(), transfer.clone());
    let job = job_with(upload_mid_transfer());

    attempt(&executor, &job).await.unwrap();

    assert_eq!(
        calls(&client),
        vec![Call::VendUploadCredentials, Call::ConfirmUpload]
    );
    assert_eq!(client.requests()[0].path, "/uploads/upl_1/credentials");
    assert_eq!(
        transfer.recorded_calls(),
        vec![(s3_credentials(), upload_mid_transfer(), job.file.clone())]
    );
}

// The backend no longer accepts the upload (409 on credentials), but confirm
// succeeds: an earlier attempt already uploaded it.
#[tokio::test]
async fn already_uploaded_upload_is_done() {
    let client = Arc::new(MockClient::default());
    client.set_vend_upload_credentials(|| Err(request_failed_err(409)));
    client.set_confirm_upload(|| Ok(*uploaded_response().upload));
    let transfer = MockObjectTransfer::new();
    let executor = LiveExecutor::new(client.clone(), token_manager(), transfer.clone());

    let prepared = executor
        .prepare(&job_with(upload_checkpoint()))
        .await
        .unwrap();

    assert_eq!(prepared, PrepareOutcome::AlreadyUploaded);
    assert_eq!(
        calls(&client),
        vec![Call::VendUploadCredentials, Call::ConfirmUpload]
    );
    assert!(transfer.recorded_calls().is_empty());
}

// A deleted (404) or failed (409) upload is replaced with a new one, which
// starts without the old multipart upload.
#[tokio::test]
async fn gone_upload_is_replaced_with_a_new_one() {
    for status in [404, 409] {
        let client = Arc::new(MockClient::default());
        client.set_vend_upload_credentials(move || Err(request_failed_err(status)));
        client.set_confirm_upload(move || Err(request_failed_err(status)));
        client.set_create_upload(|| Ok(pending_response()));
        let transfer = MockObjectTransfer::new();
        let executor = LiveExecutor::new(client.clone(), token_manager(), transfer.clone());

        let prepared = executor
            .prepare(&job_with(upload_mid_transfer()))
            .await
            .unwrap();

        assert_eq!(
            calls(&client),
            vec![
                Call::VendUploadCredentials,
                Call::ConfirmUpload,
                Call::CreateUpload
            ],
            "status {status}"
        );
        assert_eq!(prepared, ready(upload_checkpoint()), "status {status}");
    }
}

// A transient confirm failure while checking a gone upload fails the attempt
// instead of creating a new upload.
#[tokio::test]
async fn failed_check_of_a_gone_upload_keeps_it() {
    let client = Arc::new(MockClient::default());
    client.set_vend_upload_credentials(|| Err(request_failed_err(409)));
    client.set_confirm_upload(|| Err(request_failed_err(500)));
    let transfer = MockObjectTransfer::new();
    let executor = LiveExecutor::new(client.clone(), token_manager(), transfer.clone());

    let err = executor
        .prepare(&job_with(upload_checkpoint()))
        .await
        .unwrap_err();

    assert!(!err.is_terminal());
    assert_eq!(
        calls(&client),
        vec![Call::VendUploadCredentials, Call::ConfirmUpload]
    );
}

// Any other credentials failure fails the attempt, so the job keeps its saved
// upload for the next one.
#[tokio::test]
async fn credentials_failure_keeps_the_upload() {
    let client = Arc::new(MockClient::default());
    client.set_vend_upload_credentials(|| Err(request_failed_err(500)));
    let transfer = MockObjectTransfer::new();
    let executor = LiveExecutor::new(client.clone(), token_manager(), transfer.clone());

    let err = executor
        .prepare(&job_with(upload_checkpoint()))
        .await
        .unwrap_err();

    assert!(matches!(err, UploadErr::ExecutorErr(_)));
    assert!(!err.is_terminal());
    assert_eq!(calls(&client), vec![Call::VendUploadCredentials]);
    assert!(transfer.recorded_calls().is_empty());
}

fn ready(checkpoint: UploadCheckpoint) -> PrepareOutcome {
    PrepareOutcome::Ready(PreparedUpload {
        checkpoint,
        credentials: s3_credentials(),
    })
}

fn calls(client: &MockClient) -> Vec<Call> {
    client
        .requests()
        .iter()
        .map(|request| request.call.clone())
        .collect()
}

fn upload_mid_transfer() -> UploadCheckpoint {
    UploadCheckpoint {
        multipart: Some(MultipartCheckpoint {
            multipart_upload_id: "mpu_1".to_string(),
            size: 42,
            part_size: 32,
        }),
        ..upload_checkpoint()
    }
}

fn job_with(checkpoint: UploadCheckpoint) -> Job {
    let mut job = make_job("a.log");
    job.checkpoint = Some(checkpoint);
    job
}
