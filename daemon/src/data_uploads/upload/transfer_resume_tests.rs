// internal crates
use crate::data_uploads::upload::transfer::tests::*;
use crate::s3::store::PART_SIZE;
use miru_daemon::data_uploads::upload::{MultipartCheckpoint, TransferMethod, UploadCheckpoint};

#[path = "transfer_new_upload_tests.rs"]
mod new_upload;

const SIZE: u64 = PART_SIZE + 1024;
const S3_BASE: &str = "https://s3.us-east-1.amazonaws.com/my-bucket/logs/a.log";
const GCS_BASE: &str = "https://storage.googleapis.com/my-bucket/logs/a.log";

// S3 and GCS share the multipart path, so both upload only missing parts.
#[tokio::test]
async fn saved_upload_resumes_and_skips_landed_parts() {
    let temp_file = two_part_file().await;
    for creds in [s3(), gcs()] {
        let replay = replay(vec![
            list_resp(&[(1, "\"e1\"")]),
            list_resp(&[(1, "\"e1\"")]),
            part_resp("\"e2\""),
            complete_resp(),
        ]);

        let checkpoint = saved("mpu_old", SIZE);
        let attempt = run(&creds, &replay, temp_file.file(), checkpoint.clone()).await;

        attempt.result.unwrap();
        assert_eq!(attempt.prepared, checkpoint);
        assert_eq!(
            sent(&replay),
            [
                "GET ?x-id=ListParts&uploadId=mpu_old",
                "GET ?x-id=ListParts&uploadId=mpu_old",
                "PUT ?x-id=UploadPart&partNumber=2&uploadId=mpu_old",
                "POST ?uploadId=mpu_old",
            ]
        );
    }
}

#[tokio::test]
async fn gone_upload_starts_a_new_one_on_the_same_key() {
    let temp_file = two_part_file().await;
    let mut resps = vec![xml(
        404,
        "<Error><Code>NoSuchUpload</Code><Message>gone</Message></Error>",
    )];
    resps.extend(new_upload_resps("mpu_new"));
    let replay = replay(resps);

    let checkpoint = saved("mpu_old", SIZE);
    let attempt = run(&s3(), &replay, temp_file.file(), checkpoint).await;

    attempt.result.unwrap();
    assert_eq!(attempt.prepared, saved("mpu_new", SIZE));
    assert_eq!(sent(&replay)[1], "POST ?uploads");
}

// A saved upload for a file of another size, or one cut into another
// part size, starts a new one without listing its parts.
#[tokio::test]
async fn changed_size_or_part_size_starts_a_new_upload() {
    let temp_file = two_part_file().await;
    let mut other_part_size = saved("mpu_old", SIZE);
    other_part_size.multipart.as_mut().unwrap().part_size = 2 * PART_SIZE;
    for checkpoint in [saved("mpu_old", SIZE + 1), other_part_size] {
        let replay = replay(new_upload_resps("mpu_new"));

        let attempt = run(&s3(), &replay, temp_file.file(), checkpoint).await;

        attempt.result.unwrap();
        assert_eq!(attempt.prepared, saved("mpu_new", SIZE));
        assert_eq!(sent(&replay)[0], "POST ?uploads");
    }
}

// If preparing can't check the saved upload, the attempt keeps it, and
// the transfer's own part listing fails the attempt.
#[tokio::test]
async fn failed_check_keeps_the_saved_upload() {
    let temp_file = two_part_file().await;
    let replay = replay(vec![s3_access_denied_resp(), s3_access_denied_resp()]);

    let checkpoint = saved("mpu_old", SIZE);
    let attempt = run(&s3(), &replay, temp_file.file(), checkpoint.clone()).await;

    attempt.result.unwrap_err();
    assert_eq!(attempt.prepared, checkpoint);
    assert_eq!(
        sent(&replay),
        [
            "GET ?x-id=ListParts&uploadId=mpu_old",
            "GET ?x-id=ListParts&uploadId=mpu_old",
        ]
    );
}

fn s3() -> UploadCredentials {
    credentials("s3", s3_credentials_json(), Value::Null)
}

fn gcs() -> UploadCredentials {
    credentials("gcs", Value::Null, gcs_credentials_json("vended-token"))
}

fn new_upload_resps(id: &str) -> Vec<http::Response<SdkBody>> {
    vec![
        create_resp(id),
        list_resp(&[]),
        part_resp("\"e1\""),
        part_resp("\"e2\""),
        complete_resp(),
    ]
}

struct Attempt {
    result: Result<(), UploadErr>,
    prepared: UploadCheckpoint,
}

async fn run(
    creds: &UploadCredentials,
    replay: &StaticReplayClient,
    file: &File,
    mut checkpoint: UploadCheckpoint,
) -> Attempt {
    let transfer = SdkTransfer::with_http_client(replay.clone());
    if let Ok(TransferMethod::Multipart(multipart)) = transfer
        .reuse_or_create_multipart(creds, &checkpoint, file)
        .await
    {
        checkpoint.multipart = Some(multipart);
    }
    let result = transfer.transfer(creds, &checkpoint, file).await;
    Attempt {
        result,
        prepared: checkpoint,
    }
}

fn saved(id: &str, size: u64) -> UploadCheckpoint {
    UploadCheckpoint {
        multipart: Some(MultipartCheckpoint {
            multipart_upload_id: id.to_string(),
            size,
            part_size: PART_SIZE,
        }),
        ..upload_checkpoint()
    }
}

fn sent(replay: &StaticReplayClient) -> Vec<String> {
    replay
        .actual_requests()
        .map(|request| {
            let uri = request.uri().to_string();
            let rest = uri
                .strip_prefix(S3_BASE)
                .or_else(|| uri.strip_prefix(GCS_BASE))
                .unwrap_or(&uri)
                .to_string();
            format!("{} {rest}", request.method())
        })
        .collect()
}

fn replay(responses: Vec<http::Response<SdkBody>>) -> StaticReplayClient {
    StaticReplayClient::new(
        responses
            .into_iter()
            .map(|resp| ReplayEvent::new(s3_req("GET", S3_BASE), resp))
            .collect(),
    )
}

fn list_resp(landed: &[(i32, &str)]) -> http::Response<SdkBody> {
    let parts: String = landed
        .iter()
        .map(|(number, etag)| {
            format!(
                "<Part><PartNumber>{number}</PartNumber><ETag>{etag}</ETag><Size>1</Size></Part>"
            )
        })
        .collect();
    xml(
        200,
        &format!(
            "<ListPartsResult><Bucket>my-bucket</Bucket><Key>logs/a.log</Key>\
             <IsTruncated>false</IsTruncated>{parts}</ListPartsResult>"
        ),
    )
}

fn part_resp(etag: &str) -> http::Response<SdkBody> {
    http::Response::builder()
        .status(200)
        .header("ETag", etag)
        .body(SdkBody::empty())
        .unwrap()
}

fn complete_resp() -> http::Response<SdkBody> {
    xml(
        200,
        "<CompleteMultipartUploadResult><Bucket>my-bucket</Bucket>\
         <Key>logs/a.log</Key><ETag>\"final\"</ETag></CompleteMultipartUploadResult>",
    )
}

fn create_resp(id: &str) -> http::Response<SdkBody> {
    xml(
        200,
        &format!(
            "<InitiateMultipartUploadResult><Bucket>my-bucket</Bucket>\
             <Key>logs/a.log</Key><UploadId>{id}</UploadId>\
             </InitiateMultipartUploadResult>"
        ),
    )
}

fn xml(status: u16, body: &str) -> http::Response<SdkBody> {
    http::Response::builder()
        .status(status)
        .header("content-type", "application/xml")
        .body(SdkBody::from(body.to_string()))
        .unwrap()
}

async fn two_part_file() -> test_files::TempFile {
    temp_file_with(&vec![7u8; SIZE as usize]).await
}
