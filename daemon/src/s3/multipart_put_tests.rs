// internal crates
use crate::s3::{multipart::tests::*, store::tests::PRECONDITION_FAILED_XML};

#[path = "multipart_put_failure_tests.rs"]
mod put_failure;

#[tokio::test]
async fn small_file_uploads_as_single_part() {
    let key = "big.bin";
    let src = temp_file_with(b"multipart-body").await;

    let (store, replay) = store_with(vec![
        ReplayEvent::new(create_req(), create_resp()),
        ReplayEvent::new(upload_part_req(1), upload_part_resp("\"etag-part-1\"")),
        ReplayEvent::new(complete_req(), complete_resp()),
    ]);

    store
        .put_multipart(source_of(&src).await, &obj(key), &HashMap::new())
        .await
        .unwrap();

    assert_eq!(
        actual_shapes(&replay),
        vec![create_shape(), upload_part_shape(1), complete_shape()]
    );
}

#[tokio::test]
async fn complete_is_create_only() {
    let src = temp_file_with(b"multipart-body").await;
    let (store, replay) = store_with(vec![
        ReplayEvent::new(create_req(), create_resp()),
        ReplayEvent::new(upload_part_req(1), upload_part_resp("\"etag-part-1\"")),
        ReplayEvent::new(complete_req(), complete_resp()),
    ]);

    store
        .put_multipart(source_of(&src).await, &obj("big.bin"), &HashMap::new())
        .await
        .unwrap();

    let precondition = replay
        .actual_requests()
        .map(|request| request.headers().get("if-none-match").map(str::to_string))
        .collect::<Vec<_>>();
    assert_eq!(
        precondition,
        vec![None, None, Some("*".to_string())],
        "only the complete request writes the object"
    );
}

#[tokio::test]
async fn existing_object_counts_as_uploaded() {
    let src = temp_file_with(b"multipart-body").await;
    let (store, replay) = store_with(vec![
        ReplayEvent::new(create_req(), create_resp()),
        ReplayEvent::new(upload_part_req(1), upload_part_resp("\"etag-part-1\"")),
        ReplayEvent::new(complete_req(), precondition_failed_resp()),
        ReplayEvent::new(abort_req(), resp(204, &[])),
    ]);

    store
        .put_multipart(source_of(&src).await, &obj("big.bin"), &HashMap::new())
        .await
        .unwrap();

    assert_eq!(
        actual_shapes(&replay),
        vec![
            create_shape(),
            upload_part_shape(1),
            complete_shape(),
            abort_shape(),
        ]
    );
}

#[tokio::test]
async fn existing_object_in_a_200_counts_as_uploaded() {
    let src = temp_file_with(b"multipart-body").await;
    let (store, replay) = store_with(vec![
        ReplayEvent::new(create_req(), create_resp()),
        ReplayEvent::new(upload_part_req(1), upload_part_resp("\"etag-part-1\"")),
        ReplayEvent::new(complete_req(), resp_xml(200, PRECONDITION_FAILED_XML)),
        ReplayEvent::new(abort_req(), resp(204, &[])),
    ]);

    store
        .put_multipart(source_of(&src).await, &obj("big.bin"), &HashMap::new())
        .await
        .unwrap();

    assert_eq!(
        actual_shapes(&replay),
        vec![
            create_shape(),
            upload_part_shape(1),
            complete_shape(),
            abort_shape(),
        ]
    );
}

#[tokio::test]
async fn create_stamps_metadata_headers() {
    let key = "big.bin";
    let src = temp_file_with(b"multipart-body").await;
    let metadata = HashMap::from([("device_id".to_string(), "dvc_1".to_string())]);

    let (store, replay) = store_with(vec![
        ReplayEvent::new(create_req(), create_resp()),
        ReplayEvent::new(upload_part_req(1), upload_part_resp("\"etag-part-1\"")),
        ReplayEvent::new(complete_req(), complete_resp()),
    ]);

    store
        .put_multipart(source_of(&src).await, &obj(key), &metadata)
        .await
        .unwrap();

    let requests = replay.actual_requests().collect::<Vec<_>>();
    assert_eq!(
        requests[0].headers().get("x-amz-meta-device_id"),
        Some("dvc_1")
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

    let (store, _replay) = store_with(vec![ReplayEvent::new(create_req(), no_id_resp)]);

    let err = store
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

    let (store, replay) = store_with(vec![
        ReplayEvent::new(create_req(), create_resp()),
        ReplayEvent::new(upload_part_req(1), part_no_etag),
        ReplayEvent::new(abort_req(), resp(204, &[])),
    ]);

    let err = store
        .put_multipart(source_of(&src).await, &obj(key), &HashMap::new())
        .await
        .unwrap_err();
    assert!(matches!(err, S3Err::InvalidResponseErr(_)));

    assert_eq!(
        actual_shapes(&replay),
        vec![create_shape(), upload_part_shape(1), abort_shape()]
    );
}
