// standard crates
use std::collections::HashMap;
use std::time::Duration;

// internal crates
use crate::s3::store::tests::*;
use crate::test_utils::filesys::missing_file;
use miru_daemon::filesys::FileSysErr;
use miru_daemon::s3::Source;

// external crates
use aws_sdk_s3::config::retry::RetryConfig;
use aws_sdk_s3::config::StalledStreamProtectionConfig;
use aws_smithy_http_client::test_util::NeverClient;
use aws_smithy_runtime_api::client::http::{
    HttpConnector, HttpConnectorFuture, HttpConnectorSettings, SharedHttpConnector,
};
use aws_smithy_runtime_api::client::orchestrator::HttpResponse;
use aws_smithy_runtime_api::client::result::ConnectorError;
use aws_smithy_runtime_api::client::runtime_components::RuntimeComponents;
use tokio::time::Instant;

pub mod single {
    use super::*;

    #[tokio::test]
    async fn put_sends_file_body_bytes() {
        let key = "artifacts/hello.txt";
        let src = temp_file_with(b"hello world").await;
        let mock = store_expecting(
            req("PUT", "artifacts/hello.txt?x-id=PutObject"),
            resp(200, &[]),
        );

        mock.store
            .put_singlepart(source_of(&src, key).await, &obj(key), &HashMap::new())
            .await
            .unwrap();

        let requests = mock.replay.actual_requests().collect::<Vec<_>>();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method(), "PUT");
        assert_eq!(
            requests[0].uri().to_string(),
            uri("artifacts/hello.txt?x-id=PutObject")
        );
        assert_eq!(recorded_payload(requests[0]).await, b"hello world");
        assert!(requests[0]
            .headers()
            .get("authorization")
            .unwrap()
            .contains("Credential=access-key/"));
        assert_eq!(
            Some("session-token"),
            requests[0].headers().get("x-amz-security-token")
        );
    }

    #[tokio::test]
    async fn put_empty_file_succeeds() {
        let key = "artifacts/empty.txt";
        let src = temp_file_with(b"").await;
        let mock = store_expecting(
            req("PUT", "artifacts/empty.txt?x-id=PutObject"),
            resp(200, &[]),
        );

        mock.store
            .put_singlepart(source_of(&src, key).await, &obj(key), &HashMap::new())
            .await
            .unwrap();

        let requests = mock.replay.actual_requests().collect::<Vec<_>>();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method(), "PUT");
        assert_eq!(
            requests[0].uri().to_string(),
            uri("artifacts/empty.txt?x-id=PutObject")
        );
        assert_eq!(recorded_payload(requests[0]).await, b"");
    }

    #[tokio::test]
    async fn put_stamps_metadata_headers() {
        let key = "artifacts/hello.txt";
        let src = temp_file_with(b"hello world").await;
        let metadata = HashMap::from([
            ("device_id".to_string(), "dvc_1".to_string()),
            ("digest".to_string(), "sha256:abc".to_string()),
        ]);
        let mock = store_expecting(
            req("PUT", "artifacts/hello.txt?x-id=PutObject"),
            resp(200, &[]),
        );

        mock.store
            .put_singlepart(source_of(&src, key).await, &obj(key), &metadata)
            .await
            .unwrap();

        let requests = mock.replay.actual_requests().collect::<Vec<_>>();
        let header = |name: &str| requests[0].headers().get(name);
        assert_eq!(header("x-amz-meta-device_id"), Some("dvc_1"));
        assert_eq!(header("x-amz-meta-digest"), Some("sha256:abc"));
    }

    #[tokio::test]
    async fn put_is_create_only() {
        let key = "artifacts/hello.txt";
        let src = temp_file_with(b"hello world").await;
        let mock = store_expecting(
            req("PUT", "artifacts/hello.txt?x-id=PutObject"),
            resp(200, &[]),
        );

        mock.store
            .put_singlepart(source_of(&src, key).await, &obj(key), &HashMap::new())
            .await
            .unwrap();

        let requests = mock.replay.actual_requests().collect::<Vec<_>>();
        assert_eq!(requests[0].headers().get("if-none-match"), Some("*"));
    }

    #[tokio::test]
    async fn put_of_an_existing_object_counts_as_uploaded() {
        let key = "artifacts/hello.txt";
        let src = temp_file_with(b"hello world").await;
        let mock = store_expecting(
            req("PUT", "artifacts/hello.txt?x-id=PutObject"),
            precondition_failed_resp(),
        );

        mock.store
            .put_singlepart(source_of(&src, key).await, &obj(key), &HashMap::new())
            .await
            .unwrap();

        assert_eq!(mock.replay.actual_requests().count(), 1);
    }

    async fn source_of(temp_file: &test_files::TempFile, key: &str) -> Source {
        Source::open(temp_file.to_file(), &obj(key)).await.unwrap()
    }
}

pub mod access_denied {
    use super::*;

    #[tokio::test]
    async fn put_403_maps_to_request_failed() {
        let src = temp_file_with(b"x").await;
        let mock = store_expecting(
            req("PUT", "denied.txt?x-id=PutObject"),
            access_denied_resp(),
        );

        let err = mock
            .store
            .put(src.to_file(), &obj("denied.txt"), &HashMap::new())
            .await
            .unwrap_err();

        let S3Err::RequestFailedErr(inner) = &err else {
            panic!("expected RequestFailedErr, got {err:?}");
        };
        assert_eq!(
            (inner.operation.as_str(), inner.status, &inner.object),
            ("put_object", Some(403), &obj("denied.txt"))
        );
        assert_error(
            &err,
            Expected::new(Code::InternalServerError, HTTPCode::INTERNAL_SERVER_ERROR),
        );
    }
}

pub mod source_missing {
    use super::*;

    #[tokio::test]
    async fn put_missing_source_maps_to_filesys_err() {
        let mock = store_with(vec![]);
        let missing = missing_file();

        let err = mock
            .store
            .put(missing, &obj("k"), &HashMap::new())
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            S3Err::FileSysErr(FileSysErr::PathDoesNotExistErr(_))
        ));
        assert_eq!(actual_shapes(&mock.replay), vec![]);
    }

    #[tokio::test]
    async fn put_unopenable_source_maps_to_local_io_err() {
        let src = File::new("/tmp/bad\0name.bin");
        let mock = store_with(vec![]);

        let err = mock
            .store
            .put(src, &obj("k"), &HashMap::new())
            .await
            .unwrap_err();

        let S3Err::LocalIoErr(inner) = &err else {
            panic!("expected LocalIoErr, got {err:?}");
        };
        assert_eq!(
            (inner.operation.as_str(), &inner.object),
            ("open_source", &obj("k"))
        );
        assert_eq!(actual_shapes(&mock.replay), vec![]);
    }
}

pub mod stalls {
    use super::*;

    #[derive(Clone, Debug)]
    struct HangAfterFirstFrame;

    impl HttpConnector for HangAfterFirstFrame {
        fn call(&self, request: HttpRequest) -> HttpConnectorFuture {
            let mut body = request.into_body();
            HttpConnectorFuture::new(async move {
                let _ = body.frame().await;
                std::future::pending::<Result<HttpResponse, ConnectorError>>().await
            })
        }
    }

    impl HttpClient for HangAfterFirstFrame {
        fn http_connector(
            &self,
            _: &HttpConnectorSettings,
            _: &RuntimeComponents,
        ) -> SharedHttpConnector {
            SharedHttpConnector::new(self.clone())
        }
    }

    #[tokio::test(start_paused = true)]
    async fn stalled_put_maps_to_connection_err() {
        let len = 1024 * 1024;
        let temp_file = temp_file_with(&vec![0u8; len]).await;
        let src = Source::open(temp_file.to_file(), &obj("k")).await.unwrap();
        let store = store_on(NeverClient::new());
        let start = Instant::now();

        let err = store
            .put_singlepart(src, &obj("k"), &HashMap::new())
            .await
            .unwrap_err();

        assert!(matches!(err, S3Err::ConnectionErr(_)), "got {err:?}");
        assert_eq!(start.elapsed(), sdk::upload_timeout(len as u64));
    }

    #[tokio::test]
    async fn put_that_stops_sending_trips_stall_protection() {
        let dst = obj("k");
        let temp_file = temp_file_with(&vec![0u8; 256 * 1024]).await;
        let src = Source::open(temp_file.to_file(), &dst).await.unwrap();
        let fast_stall = StalledStreamProtectionConfig::enabled()
            .grace_period(Duration::from_secs(1))
            .build();
        let http_client = SharedHttpClient::new(HangAfterFirstFrame);
        let config = aws::config(test_config(), http_client, true)
            .to_builder()
            .stalled_stream_protection(fast_stall)
            .retry_config(RetryConfig::disabled())
            .build();
        let store = Store::new(Options { config, gcs: false });

        let metadata = HashMap::new();
        let put = store.put_singlepart(src, &dst, &metadata);
        let result = tokio::time::timeout(Duration::from_secs(30), put)
            .await
            .expect("stall protection ends the call");

        assert!(
            matches!(result, Err(S3Err::ConnectionErr(_))),
            "got {result:?}"
        );
    }
}
