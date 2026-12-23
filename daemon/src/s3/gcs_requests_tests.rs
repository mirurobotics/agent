// internal crates
use crate::s3::gcs::tests::*;
use crate::s3::{S3Err, Source};

mod interceptor {
    use super::*;

    #[tokio::test]
    async fn writes_are_create_only() {
        let replay = put_small_and_big(&HashMap::new()).await;

        let precondition = replay
            .actual_requests()
            .map(|request| {
                request
                    .headers()
                    .get("x-goog-if-generation-match")
                    .map(str::to_string)
            })
            .collect::<Vec<_>>();
        let zero = Some("0".to_string());
        assert_eq!(
            precondition,
            vec![zero.clone(), None, None, None, zero],
            "only PutObject and CompleteMultipartUpload write the object"
        );
        assert!(
            replay
                .actual_requests()
                .all(|request| request.headers().get("if-none-match").is_none()),
            "the S3 precondition was sent to GCS"
        );
    }

    #[tokio::test]
    async fn renames_amz_metadata_to_goog() {
        let replay = put_small_and_big(&metadata()).await;

        let requests = replay.actual_requests().collect::<Vec<_>>();
        for request in [requests[0], requests[1]] {
            assert_eq!(
                request.headers().get("x-goog-meta-device_id"),
                Some("dvc_1")
            );
            assert_eq!(request.headers().get("x-amz-meta-device_id"), None);
        }
    }

    #[tokio::test]
    async fn sets_bearer_on_every_request() {
        let replay = put_small_and_big(&HashMap::new()).await;

        let requests = replay.actual_requests().collect::<Vec<_>>();
        assert_eq!(requests.len(), 5);
        for request in &requests {
            assert_eq!(
                request.headers().get("authorization"),
                Some("Bearer gcs-token")
            );
        }
    }

    #[tokio::test]
    async fn unsendable_token_fails_before_sending() {
        let replay = StaticReplayClient::new(vec![]);
        let token = Token(SecretString::from("bad\ntoken"));
        let http_client = SharedHttpClient::new(replay.clone());
        let store = Store::new(Options {
            config: config(token, http_client),
            gcs: true,
        });
        let src = temp_file_with(b"hello world").await;

        let err = store
            .put(src.file().clone(), &obj("small.bin"), &HashMap::new())
            .await
            .unwrap_err();

        assert!(!format!("{err:?}").contains("bad\ntoken"), "token leaked");
        assert!(
            matches!(err, S3Err::ConnectionErr(_)),
            "the uploader retries a network error without counting it"
        );
        assert_eq!(replay.actual_requests().count(), 0);
    }
}

mod too_many_requests {
    use super::*;

    #[tokio::test]
    async fn too_many_requests_is_retried() {
        let replay = StaticReplayClient::new(vec![
            ReplayEvent::new(
                req("PUT", "small.bin?x-id=PutObject"),
                error_xml(429, "TooManyRequests"),
            ),
            ReplayEvent::new(
                req("PUT", "small.bin?x-id=PutObject"),
                error_xml(429, "RateLimitExceeded"),
            ),
            ReplayEvent::new(req("PUT", "small.bin?x-id=PutObject"), resp(200, &[])),
        ]);
        let src = temp_file_with(b"hello world").await;

        gcs_store(&replay)
            .put(src.file().clone(), &obj("small.bin"), &HashMap::new())
            .await
            .unwrap();

        assert_eq!(replay.actual_requests().count(), 3);
    }
}

// How the store reads GCS's answers to an upload.
mod put {
    use super::*;

    #[tokio::test]
    async fn existing_object_counts_as_uploaded() {
        let replay = StaticReplayClient::new(vec![
            ReplayEvent::new(
                req("PUT", "small.bin?x-id=PutObject"),
                error_xml(412, "PreconditionFailed"),
            ),
            ReplayEvent::new(req("POST", "big.bin?uploads"), create_resp()),
            ReplayEvent::new(req("PUT", "big.bin"), part_resp("\"e1\"")),
            ReplayEvent::new(req("PUT", "big.bin"), part_resp("\"e2\"")),
            ReplayEvent::new(req("POST", "big.bin"), error_xml(412, "PreconditionFailed")),
            ReplayEvent::new(req("DELETE", "big.bin"), resp(204, &[])),
        ]);
        let store = gcs_store(&replay);
        let small = temp_file_with(b"hello world").await;
        let big = temp_file_with(&vec![3u8; PART_SIZE as usize + 1]).await;

        let put = store
            .put(small.file().clone(), &obj("small.bin"), &HashMap::new())
            .await;
        let multipart = store
            .put(big.file().clone(), &obj("big.bin"), &HashMap::new())
            .await;

        assert!(put.is_ok(), "{put:?}");
        assert!(multipart.is_ok(), "{multipart:?}");
        let methods: Vec<_> = replay
            .actual_requests()
            .map(|request| request.method().to_string())
            .collect();
        assert_eq!(
            methods,
            ["PUT", "POST", "PUT", "PUT", "POST", "DELETE"],
            "the leftover parts should be aborted"
        );
    }

    #[tokio::test]
    async fn resumed_upload_of_an_existing_object_is_aborted() {
        let listed = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<ListPartsResult><Bucket>{BUCKET}</Bucket><Key>big.bin</Key><UploadId>{UPLOAD_ID}</UploadId><IsTruncated>false</IsTruncated><Part><PartNumber>1</PartNumber><ETag>"e1"</ETag></Part><Part><PartNumber>2</PartNumber><ETag>"e2"</ETag></Part></ListPartsResult>"#
        );
        let replay = StaticReplayClient::new(vec![
            ReplayEvent::new(req("GET", "big.bin"), resp_xml(200, &listed)),
            ReplayEvent::new(req("POST", "big.bin"), error_xml(412, "PreconditionFailed")),
            ReplayEvent::new(req("DELETE", "big.bin"), resp(204, &[])),
        ]);
        let big = temp_file_with(&vec![3u8; PART_SIZE as usize + 1]).await;
        let src = Source::open(big.file().clone(), &obj("big.bin"))
            .await
            .unwrap();

        gcs_store(&replay)
            .resume_multipart_upload(src, &obj("big.bin"), UPLOAD_ID)
            .await
            .unwrap();

        let methods: Vec<_> = replay
            .actual_requests()
            .map(|request| request.method().to_string())
            .collect();
        assert_eq!(methods, ["GET", "POST", "DELETE"]);
    }

    #[tokio::test]
    async fn access_denied_still_fails() {
        let details = "uploader@proj.iam.gserviceaccount.com does not have \
            storage.objects.create access to the Google Cloud Storage object.";
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<Error><Code>AccessDenied</Code><Message>Access denied.</Message><Details>{details}</Details></Error>"#
        );
        let replay = StaticReplayClient::new(vec![ReplayEvent::new(
            req("PUT", "small.bin?x-id=PutObject"),
            resp_xml(403, &xml),
        )]);
        let src = temp_file_with(b"hello world").await;

        let err = gcs_store(&replay)
            .put(src.file().clone(), &obj("small.bin"), &HashMap::new())
            .await
            .unwrap_err();

        let S3Err::RequestFailedErr(err) = &err else {
            panic!("expected RequestFailedErr, got: {err:?}");
        };
        assert_eq!(err.status, Some(403));
        assert!(err.msg.contains(details), "{}", err.msg);
    }

    #[tokio::test]
    async fn complete_no_such_part_is_a_failed_request() {
        let replay = StaticReplayClient::new(vec![
            ReplayEvent::new(req("POST", "big.bin?uploads"), create_resp()),
            ReplayEvent::new(req("PUT", "big.bin"), part_resp("\"e1\"")),
            ReplayEvent::new(req("PUT", "big.bin"), part_resp("\"e2\"")),
            ReplayEvent::new(req("POST", "big.bin"), error_xml(404, "NoSuchPart")),
            ReplayEvent::new(req("DELETE", "big.bin"), resp(204, &[])),
        ]);
        let bytes = vec![1u8; PART_SIZE as usize + 1];
        let src = temp_file_with(&bytes).await;

        let err = gcs_store(&replay)
            .put(src.file().clone(), &obj("big.bin"), &HashMap::new())
            .await
            .unwrap_err();

        let S3Err::RequestFailedErr(err) = &err else {
            panic!("expected RequestFailedErr, got: {err:?}");
        };
        assert_eq!(err.status, Some(404));
        assert_eq!(err.operation, "complete_multipart_upload");
        let last = replay
            .actual_requests()
            .last()
            .unwrap()
            .method()
            .to_string();
        assert_eq!(last, "DELETE", "the failed upload should be aborted");
    }
}
