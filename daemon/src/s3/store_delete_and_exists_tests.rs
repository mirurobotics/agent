// internal crates
use crate::s3::store::tests::*;

pub mod delete {
    use super::*;

    pub mod success {
        use super::*;

        #[tokio::test]
        async fn delete_removes_object() {
            let key = "blobs/data.bin";
            let (store, replay) = store_expecting(
                req("DELETE", "blobs/data.bin?x-id=DeleteObject"),
                resp(204, &[]),
            );

            store.delete(&obj(key)).await.unwrap();

            replay.assert_requests_match(IGNORED_HEADERS);
        }

        #[tokio::test]
        async fn delete_missing_key_is_idempotent() {
            let key = "blobs/never-existed.bin";
            let (store, replay) = store_expecting(
                req("DELETE", "blobs/never-existed.bin?x-id=DeleteObject"),
                resp(204, &[]),
            );

            store.delete(&obj(key)).await.unwrap();

            replay.assert_requests_match(IGNORED_HEADERS);
        }
    }

    pub mod access_denied {
        use super::*;

        #[tokio::test]
        async fn delete_403_maps_to_request_failed() {
            let (store, _replay) = store_expecting(
                req("DELETE", "denied.txt?x-id=DeleteObject"),
                access_denied_resp(),
            );

            let err = store.delete(&obj("denied.txt")).await.unwrap_err();

            assert!(matches!(err, S3Err::RequestFailedErr(_)));
        }
    }
}

pub mod exists {
    use super::*;

    pub mod present {
        use super::*;

        #[tokio::test]
        async fn head_200_returns_true() {
            let key = "blobs/data.bin";
            let (store, _replay) = store_expecting(req("HEAD", "blobs/data.bin"), resp(200, &[]));

            assert!(store.exists(&obj(key)).await.unwrap());
        }
    }

    pub mod absent {
        use super::*;

        #[tokio::test]
        async fn head_404_returns_false() {
            let key = "missing.txt";
            let (store, _replay) = store_expecting(req("HEAD", "missing.txt"), resp(404, &[]));

            assert!(!store.exists(&obj(key)).await.unwrap());
        }
    }

    pub mod access_denied {
        use super::*;

        #[tokio::test]
        async fn head_403_propagates_as_request_failed() {
            let (store, _replay) = store_expecting(req("HEAD", "denied.txt"), resp(403, &[]));

            let err = store.exists(&obj("denied.txt")).await.unwrap_err();

            assert!(matches!(err, S3Err::RequestFailedErr(_)));
        }
    }
}
