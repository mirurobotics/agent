// internal crates
use crate::s3::multipart::tests::resume::*;

#[tokio::test]
async fn resume_expired_upload_maps_to_no_such_upload() {
    let temp_file = two_part_file().await;
    let src = source_of(&temp_file).await;

    let (store, replay) = store_with(vec![ReplayEvent::new(
        list_parts_req(),
        resp_xml(404, NO_SUCH_UPLOAD_XML),
    )]);

    let err = store
        .resume_multipart_upload(src, &obj("big.bin"), UPLOAD_ID)
        .await
        .unwrap_err();

    assert!(matches!(err, S3Err::NoSuchUploadErr(_)));
    assert!(matches!(err.code(), Code::ResourceNotFound));
    assert_eq!(err.http_status().as_u16(), 404);

    assert_eq!(actual_shapes(&replay), vec![list_parts_shape()]);
}

#[tokio::test]
async fn open_upload_is_found() {
    let (store, replay) = store_with(vec![ReplayEvent::new(
        list_parts_req(),
        list_parts_resp(&[], None),
    )]);

    let found = store
        .has_multipart_upload(&obj("big.bin"), UPLOAD_ID)
        .await
        .unwrap();

    assert!(found);
    assert_eq!(actual_shapes(&replay), vec![list_parts_shape()]);
}

#[tokio::test]
async fn completed_or_aborted_upload_is_not_found() {
    let (store, replay) = store_with(vec![ReplayEvent::new(
        list_parts_req(),
        resp_xml(404, NO_SUCH_UPLOAD_XML),
    )]);

    let found = store
        .has_multipart_upload(&obj("big.bin"), UPLOAD_ID)
        .await
        .unwrap();

    assert!(!found);
    assert_eq!(actual_shapes(&replay), vec![list_parts_shape()]);
}

#[tokio::test]
async fn resume_part_failure_does_not_abort() {
    let temp_file = two_part_file().await;
    let src = source_of(&temp_file).await;

    let (store, replay) = store_with(vec![
        ReplayEvent::new(
            list_parts_req(),
            list_parts_resp(&[(1, "\"landed-1\"", PART_SIZE)], None),
        ),
        ReplayEvent::new(upload_part_req(2), access_denied_resp()),
    ]);

    let err = store
        .resume_multipart_upload(src, &obj("big.bin"), UPLOAD_ID)
        .await
        .unwrap_err();
    assert!(matches!(err, S3Err::RequestFailedErr(_)));

    assert_eq!(
        actual_shapes(&replay),
        vec![list_parts_shape(), upload_part_shape(2)]
    );
}

#[tokio::test]
async fn resume_of_an_existing_object_is_aborted() {
    let temp_file = two_part_file().await;
    let src = source_of(&temp_file).await;

    let (store, replay) = store_with(vec![
        ReplayEvent::new(
            list_parts_req(),
            list_parts_resp(
                &[(1, "\"landed-1\"", PART_SIZE), (2, "\"landed-2\"", 1024)],
                None,
            ),
        ),
        ReplayEvent::new(complete_req(), precondition_failed_resp()),
        ReplayEvent::new(abort_req(), resp(204, &[])),
    ]);

    store
        .resume_multipart_upload(src, &obj("big.bin"), UPLOAD_ID)
        .await
        .unwrap();

    assert_eq!(
        actual_shapes(&replay),
        vec![list_parts_shape(), complete_shape(), abort_shape()]
    );
}
