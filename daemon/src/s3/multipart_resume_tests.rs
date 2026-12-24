// internal crates
use crate::s3::multipart::tests::*;

#[path = "multipart_resume_failure_tests.rs"]
mod resume_failure;

const NO_SUCH_UPLOAD_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Error><Code>NoSuchUpload</Code><Message>The specified upload does not exist.</Message></Error>"#;

#[tokio::test]
async fn resume_skips_landed_parts() {
    let temp_file = two_part_file().await;
    let src = source_of(&temp_file).await;

    let mock = store_with(vec![
        ReplayEvent::new(
            list_parts_req(),
            list_parts_resp(&[(1, "\"landed-1\"", PART_SIZE)], None),
        ),
        ReplayEvent::new(upload_part_req(2), upload_part_resp("\"fresh-2\"")),
        ReplayEvent::new(complete_req(), complete_resp()),
    ]);

    mock.store
        .resume_multipart_upload(src, &obj("big.bin"), UPLOAD_ID)
        .await
        .unwrap();

    assert_eq!(
        actual_shapes(&mock.replay),
        vec![list_parts_shape(), upload_part_shape(2), complete_shape()]
    );

    assert_complete_manifest(&mock.replay, &[(1, "landed-1"), (2, "fresh-2")]);
}

#[tokio::test]
async fn open_upload_is_found() {
    let mock = store_with(vec![ReplayEvent::new(
        list_parts_req(),
        list_parts_resp(&[], None),
    )]);

    let found = mock
        .store
        .has_multipart_upload(&obj("big.bin"), UPLOAD_ID)
        .await
        .unwrap();

    assert!(found);
    assert_eq!(actual_shapes(&mock.replay), vec![list_parts_shape()]);
}

#[tokio::test]
async fn completed_or_aborted_upload_is_not_found() {
    let mock = store_with(vec![ReplayEvent::new(
        list_parts_req(),
        resp_xml(404, NO_SUCH_UPLOAD_XML),
    )]);

    let found = mock
        .store
        .has_multipart_upload(&obj("big.bin"), UPLOAD_ID)
        .await
        .unwrap();

    assert!(!found);
    assert_eq!(actual_shapes(&mock.replay), vec![list_parts_shape()]);
}

#[tokio::test]
async fn resume_merges_paginated_list_parts() {
    let temp_file = two_part_file().await;
    let src = source_of(&temp_file).await;

    let page2_req = req("GET", &list_parts_page2_query());

    let mock = store_with(vec![
        ReplayEvent::new(
            list_parts_req(),
            list_parts_resp(&[(1, "\"landed-1\"", PART_SIZE)], Some(1)),
        ),
        ReplayEvent::new(
            page2_req,
            list_parts_resp(&[(2, "\"landed-2\"", 1024)], None),
        ),
        ReplayEvent::new(complete_req(), complete_resp()),
    ]);

    mock.store
        .resume_multipart_upload(src, &obj("big.bin"), UPLOAD_ID)
        .await
        .unwrap();

    assert_eq!(
        actual_shapes(&mock.replay),
        vec![
            list_parts_shape(),
            list_parts_page2_shape(),
            complete_shape()
        ]
    );

    let requests = mock.replay.actual_requests().collect::<Vec<_>>();
    assert!(requests[1]
        .uri()
        .to_string()
        .contains("part-number-marker=1"));
}

#[tokio::test]
async fn resume_zero_landed_uploads_all() {
    let temp_file = two_part_file().await;
    let src = source_of(&temp_file).await;

    let mock = store_with(vec![
        ReplayEvent::new(list_parts_req(), list_parts_resp(&[], None)),
        ReplayEvent::new(upload_part_req(1), upload_part_resp("\"fresh-1\"")),
        ReplayEvent::new(upload_part_req(2), upload_part_resp("\"fresh-2\"")),
        ReplayEvent::new(complete_req(), complete_resp()),
    ]);

    mock.store
        .resume_multipart_upload(src, &obj("big.bin"), UPLOAD_ID)
        .await
        .unwrap();

    assert_eq!(
        actual_shapes(&mock.replay),
        vec![
            list_parts_shape(),
            upload_part_shape(1),
            upload_part_shape(2),
            complete_shape(),
        ]
    );
}

#[tokio::test]
async fn resume_all_landed_uploads_nothing() {
    let temp_file = two_part_file().await;
    let src = source_of(&temp_file).await;

    let mock = store_with(vec![
        ReplayEvent::new(
            list_parts_req(),
            list_parts_resp(
                &[(1, "\"landed-1\"", PART_SIZE), (2, "\"landed-2\"", 1024)],
                None,
            ),
        ),
        ReplayEvent::new(complete_req(), complete_resp()),
    ]);

    mock.store
        .resume_multipart_upload(src, &obj("big.bin"), UPLOAD_ID)
        .await
        .unwrap();

    assert_eq!(
        actual_shapes(&mock.replay),
        vec![list_parts_shape(), complete_shape()]
    );

    assert_complete_manifest(&mock.replay, &[(1, "landed-1"), (2, "landed-2")]);
}

#[tokio::test]
async fn resume_uploads_a_listed_part_without_an_etag_again() {
    let temp_file = two_part_file().await;
    let src = source_of(&temp_file).await;
    let listed = list_parts_xml(&[(1, "\"landed-1\"", PART_SIZE), (2, "", 1024)], None)
        .replace("<ETag></ETag>", "");

    let mock = store_with(vec![
        ReplayEvent::new(list_parts_req(), resp_xml(200, &listed)),
        ReplayEvent::new(upload_part_req(2), upload_part_resp("\"fresh-2\"")),
        ReplayEvent::new(complete_req(), complete_resp()),
    ]);

    mock.store
        .resume_multipart_upload(src, &obj("big.bin"), UPLOAD_ID)
        .await
        .unwrap();

    assert_complete_manifest(&mock.replay, &[(1, "landed-1"), (2, "fresh-2")]);
}

async fn two_part_file() -> test_files::TempFile {
    let bytes = vec![7u8; (PART_SIZE + 1024) as usize];
    temp_file_with(&bytes).await
}

fn list_parts_req() -> http::Request<SdkBody> {
    req(
        "GET",
        &format!("big.bin?x-id=ListParts&uploadId={UPLOAD_ID}"),
    )
}

fn list_parts_shape() -> RequestShape {
    shape(
        "GET",
        &format!("big.bin?x-id=ListParts&uploadId={UPLOAD_ID}"),
    )
}

fn list_parts_page2_shape() -> RequestShape {
    shape("GET", &list_parts_page2_query())
}

fn list_parts_page2_query() -> String {
    format!("big.bin?x-id=ListParts&part-number-marker=1&uploadId={UPLOAD_ID}")
}

fn list_parts_resp(
    parts: &[(i32, &str, u64)],
    next_marker: Option<i32>,
) -> http::Response<SdkBody> {
    resp_xml(200, &list_parts_xml(parts, next_marker))
}

fn list_parts_xml(parts: &[(i32, &str, u64)], next_marker: Option<i32>) -> String {
    let mut body = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<ListPartsResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Bucket>test-bucket</Bucket><Key>big.bin</Key><UploadId>test-upload-id</UploadId>"#,
    );
    match next_marker {
        Some(marker) => body.push_str(&format!(
            "<IsTruncated>true</IsTruncated><NextPartNumberMarker>{marker}</NextPartNumberMarker>"
        )),
        None => body.push_str("<IsTruncated>false</IsTruncated>"),
    }
    for (number, etag, size) in parts {
        body.push_str(&format!(
            "<Part><PartNumber>{number}</PartNumber><ETag>{etag}</ETag><Size>{size}</Size></Part>"
        ));
    }
    body.push_str("</ListPartsResult>");
    body
}
