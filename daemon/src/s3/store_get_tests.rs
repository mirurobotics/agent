// internal crates
use crate::s3::store::tests::*;

pub mod success {
    use super::*;

    #[tokio::test]
    async fn get_streams_body_to_file() {
        let key = "blobs/data.bin";
        let payload = b"\x00\x01\x02binary-body\xff".to_vec();
        let dest = test_files::temp("s3-dest").unwrap();
        let mock = store_expecting(
            req("GET", "blobs/data.bin?x-id=GetObject"),
            resp(200, &payload),
        );

        mock.store.get(&obj(key), dest.file()).await.unwrap();

        assert_eq!(files::read_bytes(dest.file()).await.unwrap(), payload);
        mock.replay.assert_requests_match(IGNORED_HEADERS);
    }

    #[tokio::test]
    async fn get_overwrites_existing_destination() {
        let key = "blobs/data.bin";
        let dest = test_files::temp("s3-dest").unwrap();
        files::write_bytes(
            dest.file(),
            b"OLD-STALE-CONTENT",
            WriteOptions::OVERWRITE_NONATOMIC,
        )
        .await
        .unwrap();
        let new_payload = b"NEW".to_vec();
        let mock = store_expecting(
            req("GET", "blobs/data.bin?x-id=GetObject"),
            resp(200, &new_payload),
        );

        mock.store.get(&obj(key), dest.file()).await.unwrap();

        assert_eq!(files::read_bytes(dest.file()).await.unwrap(), new_payload);
        mock.replay.assert_requests_match(IGNORED_HEADERS);
    }

    #[tokio::test]
    async fn get_empty_object_writes_empty_file() {
        let key = "blobs/empty.bin";
        let dest = test_files::temp("s3-dest").unwrap();
        let mock = store_expecting(req("GET", "blobs/empty.bin?x-id=GetObject"), resp(200, &[]));

        mock.store.get(&obj(key), dest.file()).await.unwrap();

        assert!(files::read_bytes(dest.file()).await.unwrap().is_empty());
        mock.replay.assert_requests_match(IGNORED_HEADERS);
    }
}

pub mod dest_unwritable {
    use super::*;

    #[tokio::test]
    async fn get_to_missing_parent_dir_maps_to_local_io_err() {
        let key = "blobs/data.bin";
        let dest = File::new("/nonexistent/dir/out.bin");
        let mock = store_expecting(
            req("GET", "blobs/data.bin?x-id=GetObject"),
            resp(200, b"body"),
        );

        let err = mock.store.get(&obj(key), &dest).await.unwrap_err();

        assert!(matches!(err, S3Err::LocalIoErr(_)));
        assert!(!dest.path().exists());
    }
}

pub mod truncated_body {
    use super::*;

    #[tokio::test]
    async fn get_truncated_body_maps_to_connection_err() {
        let key = "blobs/truncated.bin";
        let dest = test_files::temp("s3-dest").unwrap();
        let mock = store_expecting(
            req("GET", "blobs/truncated.bin?x-id=GetObject"),
            truncated_resp(),
        );

        let err = mock.store.get(&obj(key), dest.file()).await.unwrap_err();

        assert!(matches!(err, S3Err::ConnectionErr(_)));
        assert!(err.is_network_conn_err());
    }

    fn truncated_resp() -> http::Response<SdkBody> {
        http::Response::builder()
            .status(200)
            .header("content-length", "100")
            .body(SdkBody::from(&b"short-body-1234"[..]))
            .unwrap()
    }
}

pub mod not_found {
    use super::*;

    const NO_SUCH_KEY_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Error><Code>NoSuchKey</Code><Message>The specified key does not exist.</Message><Key>missing.txt</Key><RequestId>REQ123</RequestId></Error>"#;

    #[tokio::test]
    async fn get_missing_maps_to_not_found() {
        let key = "missing.txt";
        let dest = test_files::temp("s3-dest").unwrap();
        let mock = store_expecting(
            req("GET", "missing.txt?x-id=GetObject"),
            resp_xml(404, NO_SUCH_KEY_XML),
        );

        let err = mock.store.get(&obj(key), dest.file()).await.unwrap_err();

        assert!(matches!(err, S3Err::ObjectNotFoundErr(_)));
        assert_error(
            &err,
            Expected::new(Code::ResourceNotFound, HTTPCode::NOT_FOUND),
        );
    }
}

pub mod access_denied {
    use super::*;

    #[tokio::test]
    async fn get_403_maps_to_request_failed() {
        let dest = test_files::temp("s3-dest").unwrap();
        let mock = store_expecting(
            req("GET", "denied.txt?x-id=GetObject"),
            access_denied_resp(),
        );

        let err = mock
            .store
            .get(&obj("denied.txt"), dest.file())
            .await
            .unwrap_err();

        assert!(matches!(err, S3Err::RequestFailedErr(_)));
    }
}

pub mod transport_failure {
    use super::*;

    #[tokio::test]
    async fn transport_failure_maps_to_connection_err() {
        let dest = test_files::temp("s3-dest").unwrap();
        let mock = store_with(vec![]);

        let err = mock
            .store
            .get(&obj("any.txt"), dest.file())
            .await
            .unwrap_err();

        assert!(matches!(err, S3Err::ConnectionErr(_)));
        assert!(err.is_network_conn_err());
    }
}
