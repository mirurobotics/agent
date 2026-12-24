// internal crates
use crate::s3::multipart::tests::put::*;

#[tokio::test]
async fn create_failure_maps_to_request_failed() {
    let key = "big.bin";
    let src = temp_file_with(b"multipart-body").await;

    let mock = store_with(vec![ReplayEvent::new(create_req(), access_denied_resp())]);

    let err = mock
        .store
        .put_multipart(source_of(&src).await, &obj(key), &HashMap::new())
        .await
        .unwrap_err();
    assert!(matches!(err, S3Err::RequestFailedErr(_)));
}

#[tokio::test]
async fn part_failure_triggers_abort() {
    let key = "big.bin";
    let src = temp_file_with(b"multipart-body").await;

    let mock = store_with(vec![
        ReplayEvent::new(create_req(), create_resp()),
        ReplayEvent::new(upload_part_req(1), access_denied_resp()),
        ReplayEvent::new(abort_req(), resp(204, &[])),
    ]);

    let err = mock
        .store
        .put_multipart(source_of(&src).await, &obj(key), &HashMap::new())
        .await
        .unwrap_err();
    assert!(matches!(err, S3Err::RequestFailedErr(_)));

    assert_eq!(
        actual_shapes(&mock.replay),
        vec![create_shape(), upload_part_shape(1), abort_shape()]
    );
}

#[tokio::test]
async fn complete_failure_triggers_abort() {
    let key = "big.bin";
    let src = temp_file_with(b"multipart-body").await;

    let mock = store_with(vec![
        ReplayEvent::new(create_req(), create_resp()),
        ReplayEvent::new(upload_part_req(1), upload_part_resp("\"etag-part-1\"")),
        ReplayEvent::new(complete_req(), access_denied_resp()),
        ReplayEvent::new(abort_req(), resp(204, &[])),
    ]);

    let err = mock
        .store
        .put_multipart(source_of(&src).await, &obj(key), &HashMap::new())
        .await
        .unwrap_err();
    assert!(matches!(err, S3Err::RequestFailedErr(_)));

    assert_eq!(
        actual_shapes(&mock.replay),
        vec![
            create_shape(),
            upload_part_shape(1),
            complete_shape(),
            abort_shape(),
        ]
    );
}

#[tokio::test]
async fn failing_abort_does_not_mask_original_error() {
    let key = "big.bin";
    let src = temp_file_with(b"multipart-body").await;

    let mock = store_with(vec![
        ReplayEvent::new(create_req(), create_resp()),
        ReplayEvent::new(upload_part_req(1), access_denied_resp()),
        ReplayEvent::new(abort_req(), access_denied_resp()),
    ]);

    let err = mock
        .store
        .put_multipart(source_of(&src).await, &obj(key), &HashMap::new())
        .await
        .unwrap_err();
    let S3Err::RequestFailedErr(err) = &err else {
        panic!("expected RequestFailedErr, got {err:?}");
    };
    assert_eq!(err.operation, "upload_part");

    assert_eq!(
        actual_shapes(&mock.replay),
        vec![create_shape(), upload_part_shape(1), abort_shape()]
    );
}

#[tokio::test]
async fn source_truncated_after_open_maps_to_local_io_err() {
    let src = temp_file_with(b"multipart-body").await;
    let source = source_of(&src).await;
    tokio::fs::OpenOptions::new()
        .write(true)
        .open(src.file().path())
        .await
        .unwrap()
        .set_len(4)
        .await
        .unwrap();

    let mock = store_with(vec![
        ReplayEvent::new(create_req(), create_resp()),
        ReplayEvent::new(abort_req(), resp(204, &[])),
    ]);

    let err = mock
        .store
        .put_multipart(source, &obj("big.bin"), &HashMap::new())
        .await
        .unwrap_err();

    assert!(matches!(err, S3Err::LocalIoErr(_)));
    assert_eq!(
        actual_shapes(&mock.replay),
        vec![create_shape(), abort_shape()]
    );
}

#[tokio::test]
async fn create_without_upload_id_maps_to_invalid_response() {
    let key = "big.bin";
    let src = temp_file_with(b"multipart-body").await;

    let no_id_resp = http::Response::builder()
    .status(200)
    .header("content-type", "application/xml")
    .body(SdkBody::from(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<InitiateMultipartUploadResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Bucket>{BUCKET}</Bucket><Key>big.bin</Key></InitiateMultipartUploadResult>"#
    )))
    .unwrap();

    let mock = store_with(vec![ReplayEvent::new(create_req(), no_id_resp)]);

    let err = mock
        .store
        .put_multipart(source_of(&src).await, &obj(key), &HashMap::new())
        .await
        .unwrap_err();
    assert!(matches!(err, S3Err::InvalidResponseErr(_)));
}

#[tokio::test]
async fn part_without_etag_maps_to_invalid_response() {
    let key = "big.bin";
    let src = temp_file_with(b"multipart-body").await;

    let part_no_etag = http::Response::builder()
        .status(200)
        .body(SdkBody::empty())
        .unwrap();

    let mock = store_with(vec![
        ReplayEvent::new(create_req(), create_resp()),
        ReplayEvent::new(upload_part_req(1), part_no_etag),
        ReplayEvent::new(abort_req(), resp(204, &[])),
    ]);

    let err = mock
        .store
        .put_multipart(source_of(&src).await, &obj(key), &HashMap::new())
        .await
        .unwrap_err();
    assert!(matches!(err, S3Err::InvalidResponseErr(_)));

    assert_eq!(
        actual_shapes(&mock.replay),
        vec![create_shape(), upload_part_shape(1), abort_shape()]
    );
}
