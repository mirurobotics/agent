// internal crates
use crate::s3::{multipart::tests::*, store::tests::store_on};

// external crates
use aws_smithy_http_client::test_util::NeverClient;
use tokio::time::Instant;

#[tokio::test(start_paused = true)]
async fn stalled_upload_part_maps_to_connection_err() {
    let len: u64 = 64 * 1024;
    let temp_file = temp_file_with(&vec![0u8; len as usize]).await;
    let src = Source::open(temp_file.to_file(), &obj("big.bin"))
        .await
        .unwrap();
    let store = store_on(NeverClient::new());
    let start = Instant::now();

    let err = store
        .upload_part(&src, &obj("big.bin"), UPLOAD_ID, 1, 0, len)
        .await
        .unwrap_err();

    assert!(matches!(err, S3Err::ConnectionErr(_)), "got {err:?}");
    assert_eq!(start.elapsed(), sdk::upload_timeout(len));
}

#[tokio::test(start_paused = true)]
async fn stalled_complete_maps_to_connection_err() {
    let store = store_on(NeverClient::new());
    let part = CompletedPart::builder()
        .part_number(1)
        .e_tag("\"e1\"")
        .build();
    let start = Instant::now();

    let err = store
        .complete_multipart_upload(&obj("big.bin"), UPLOAD_ID, &[part])
        .await
        .unwrap_err();

    assert!(matches!(err, S3Err::ConnectionErr(_)), "got {err:?}");
    assert_eq!(start.elapsed(), sdk::COMPLETE_TIMEOUT);
}

#[tokio::test(start_paused = true)]
async fn stalled_abort_maps_to_connection_err() {
    let store = store_on(NeverClient::new());
    let start = Instant::now();

    let err = store
        .abort_multipart_upload(&obj("big.bin"), UPLOAD_ID)
        .await
        .unwrap_err();

    assert!(matches!(err, S3Err::ConnectionErr(_)), "got {err:?}");
    assert_eq!(start.elapsed(), sdk::ABORT_TIMEOUT);
}
