// internal crates
use crate::data_uploads::upload::transfer::tests::resume::*;

#[tokio::test]
async fn new_upload_is_prepared_then_uploaded() {
    let temp_file = two_part_file().await;
    let replay = replay(new_upload_resps("mpu_new"));

    let attempt = run(&s3(), &replay, temp_file.file(), upload_checkpoint()).await;

    attempt.result.unwrap();
    assert_eq!(attempt.prepared, saved("mpu_new", SIZE));
    assert_eq!(
        sent(&replay),
        [
            "POST ?uploads",
            "GET ?x-id=ListParts&uploadId=mpu_new",
            "PUT ?x-id=UploadPart&partNumber=1&uploadId=mpu_new",
            "PUT ?x-id=UploadPart&partNumber=2&uploadId=mpu_new",
            "POST ?uploadId=mpu_new",
        ]
    );
}

// A failed part leaves the new upload open for the next attempt: no
// abort is sent.
#[tokio::test]
async fn failed_part_does_not_abort() {
    let temp_file = two_part_file().await;
    let replay = replay(vec![
        create_resp("mpu_new"),
        list_resp(&[]),
        s3_access_denied_resp(),
    ]);

    let attempt = run(&s3(), &replay, temp_file.file(), upload_checkpoint()).await;

    attempt.result.unwrap_err();
    assert_eq!(attempt.prepared, saved("mpu_new", SIZE));
    assert_eq!(
        sent(&replay),
        [
            "POST ?uploads",
            "GET ?x-id=ListParts&uploadId=mpu_new",
            "PUT ?x-id=UploadPart&partNumber=1&uploadId=mpu_new",
        ]
    );
}

// If preparing can't start a multipart upload, the transfer starts one
// and runs it start to finish, without saving it.
#[tokio::test]
async fn failed_start_uploads_in_one_run() {
    let temp_file = two_part_file().await;
    let replay = replay(vec![
        s3_access_denied_resp(),
        create_resp("mpu_2"),
        part_resp("\"e1\""),
        part_resp("\"e2\""),
        complete_resp(),
    ]);

    let attempt = run(&s3(), &replay, temp_file.file(), upload_checkpoint()).await;

    attempt.result.unwrap();
    assert_eq!(attempt.prepared, upload_checkpoint());
    assert_eq!(
        sent(&replay),
        [
            "POST ?uploads",
            "POST ?uploads",
            "PUT ?x-id=UploadPart&partNumber=1&uploadId=mpu_2",
            "PUT ?x-id=UploadPart&partNumber=2&uploadId=mpu_2",
            "POST ?uploadId=mpu_2",
        ]
    );
}
