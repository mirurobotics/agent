// standard crates
use std::future::Future;

// internal crates
use crate::data_uploads::upload::{
    errors::{classified_executor_err, executor_err, TransferErr, UploadErr},
    job::{MultipartCheckpoint, UploadCheckpoint},
};
use crate::filesys::File;
use crate::s3;
use backend_api::models::upload_credentials::Scheme;
use backend_api::models::{S3UploadCredentials, UploadCredentials};

// external crates
use aws_sdk_s3::config::SharedHttpClient;
use tracing::info;

/// Cancel safe: either future may be dropped at any await point.
pub trait ObjectTransfer: Send + Sync {
    /// Returns the saved multipart upload only if it still matches `file`.
    fn reuse_or_create_multipart(
        &self,
        credentials: &UploadCredentials,
        checkpoint: &UploadCheckpoint,
        file: &File,
    ) -> impl Future<Output = Result<TransferMethod, UploadErr>> + Send;

    /// Transfers the file, resuming `checkpoint.multipart` if it matches the file.
    fn transfer(
        &self,
        credentials: &UploadCredentials,
        checkpoint: &UploadCheckpoint,
        file: &File,
    ) -> impl Future<Output = Result<(), UploadErr>> + Send;
}

/// How [`ObjectTransfer::transfer`] sends a file.
#[derive(Debug, PartialEq)]
pub enum TransferMethod {
    /// In parts, through this multipart upload.
    Multipart(MultipartCheckpoint),
    /// In one request, since the file fits in one part.
    SinglePart,
}

/// Uses aws-sdk-s3 for both S3 and GCS, the latter through its S3-compatible XML API.
pub struct SdkTransfer {
    http_client: SharedHttpClient,
    s3_force_path_style: bool,
}

/// Every upload through this transfer shares one HTTPS client and its connection pool.
impl Default for SdkTransfer {
    fn default() -> Self {
        Self {
            http_client: s3::sdk::http_client(),
            s3_force_path_style: false,
        }
    }
}

impl ObjectTransfer for SdkTransfer {
    async fn reuse_or_create_multipart(
        &self,
        credentials: &UploadCredentials,
        checkpoint: &UploadCheckpoint,
        file: &File,
    ) -> Result<TransferMethod, UploadErr> {
        let store = self.store_for(credentials)?;
        reuse_or_create_multipart(&store, checkpoint, file)
            .await
            .map_err(classified_executor_err)
    }

    async fn transfer(
        &self,
        credentials: &UploadCredentials,
        checkpoint: &UploadCheckpoint,
        file: &File,
    ) -> Result<(), UploadErr> {
        info!(
            "upload: transferring file {} via scheme {:?} to bucket {} key {}",
            file, credentials.scheme, checkpoint.bucket_name, checkpoint.object_key
        );
        let store = self.store_for(credentials)?;
        resume_or_put(&store, checkpoint, file)
            .await
            .map_err(classified_executor_err)
    }
}

impl SdkTransfer {
    #[cfg(test)]
    pub(crate) fn with_http_client(
        http_client: impl aws_sdk_s3::config::HttpClient + 'static,
    ) -> Self {
        Self {
            http_client: SharedHttpClient::new(http_client),
            s3_force_path_style: true,
        }
    }

    fn store_for(&self, credentials: &UploadCredentials) -> Result<s3::Store, UploadErr> {
        match credentials.scheme {
            Scheme::S3 => {
                let creds = credentials
                    .s3_credentials
                    .as_deref()
                    .ok_or_else(|| executor_err(TransferErr::MissingS3Credentials))?;
                Ok(self.s3_store(s3_config(creds)))
            }
            Scheme::Gcs => {
                let creds = credentials
                    .gcs_credentials
                    .as_deref()
                    .ok_or_else(|| executor_err(TransferErr::MissingGcsCredentials))?;
                let token = s3::gcs::Token::new(creds.access_token.clone())
                    .ok_or_else(|| executor_err(TransferErr::InvalidGcsToken))?;
                Ok(self.gcs_store(token))
            }
            Scheme::SchemeUnknown => Err(executor_err(TransferErr::UnrecognizedScheme)),
        }
    }

    fn s3_store(&self, cfg: s3::Config) -> s3::Store {
        let config = s3::aws::config(cfg, self.http_client.clone(), self.s3_force_path_style);
        s3::Store::new(s3::Options { config, gcs: false })
    }

    fn gcs_store(&self, token: s3::gcs::Token) -> s3::Store {
        let config = s3::gcs::config(token, self.http_client.clone());
        s3::Store::new(s3::Options { config, gcs: true })
    }
}

async fn reuse_or_create_multipart(
    store: &s3::Store,
    checkpoint: &UploadCheckpoint,
    file: &File,
) -> Result<TransferMethod, s3::S3Err> {
    let object = checkpoint.object();
    let src = s3::Source::open(file.clone(), &object).await?;
    if src.size <= s3::store::PART_SIZE {
        return Ok(TransferMethod::SinglePart);
    }
    if let Some(saved) = checkpoint.resumable_multipart(&src) {
        let id = &saved.multipart_upload_id;
        if store.has_multipart_upload(&object, id).await? {
            return Ok(TransferMethod::Multipart(saved.clone()));
        }
        info!("upload: multipart upload {id} for {object} is gone");
    }
    let id = store
        .create_multipart_upload(&object, &checkpoint.metadata)
        .await?;
    info!("upload: started multipart upload {id} for {object}");
    Ok(TransferMethod::Multipart(MultipartCheckpoint {
        multipart_upload_id: id,
        size: src.size,
        part_size: s3::Store::part_size_for(src.size),
    }))
}

async fn resume_or_put(
    store: &s3::Store,
    checkpoint: &UploadCheckpoint,
    file: &File,
) -> Result<(), s3::S3Err> {
    let object = checkpoint.object();
    let src = s3::Source::open(file.clone(), &object).await?;
    match checkpoint.resumable_multipart(&src) {
        Some(multipart) => {
            let id = &multipart.multipart_upload_id;
            info!("upload: resuming multipart upload {id} for {object}");
            store.resume_multipart_upload(src, &object, id).await
        }
        None => store.put(file.clone(), &object, &checkpoint.metadata).await,
    }
}

fn s3_config(creds: &S3UploadCredentials) -> s3::Config {
    s3::Config {
        creds: s3::Credentials {
            access_key_id: creds.access_key_id.clone(),
            secret_access_key: creds.secret_access_key.clone(),
            session_token: creds.session_token.clone(),
        },
        region: creds.region.clone(),
    }
}

#[cfg(test)]
#[path = "."]
mod tests {
    // internal crates
    use super::s3_config;
    use crate::test_utils::{
        filesys::{files as test_files, missing_file},
        upload::{s3_credentials_json, upload_checkpoint},
    };
    use backend_api::models::{S3UploadCredentials, UploadCredentials};
    use miru_daemon::data_uploads::upload::errors::TransferErr;
    use miru_daemon::data_uploads::upload::{ObjectTransfer, SdkTransfer, UploadErr};
    use miru_daemon::errors::Error as ErrorTrait;
    use miru_daemon::filesys::{files, File, WriteOptions};

    // external crates
    use aws_smithy_http_client::test_util::{ReplayEvent, StaticReplayClient};
    use aws_smithy_types::body::SdkBody;
    use serde_json::{json, Value};

    #[path = "transfer_gcs_tests.rs"]
    mod gcs;

    const S3_PUT_URI: &str =
        "https://s3.us-east-1.amazonaws.com/my-bucket/logs/a.log?x-id=PutObject";

    const ACCESS_DENIED_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Error><Code>AccessDenied</Code><Message>Access Denied</Message><RequestId>REQ403</RequestId></Error>"#;

    #[tokio::test]
    async fn unknown_scheme_is_unsupported() {
        let creds = credentials("something-new", s3_credentials_json(), Value::Null);
        let err = SdkTransfer::default()
            .transfer(&creds, &upload_checkpoint(), &File::new("/data/a.log"))
            .await
            .unwrap_err();

        assert!(
            matches!(transfer_err(&err), TransferErr::UnrecognizedScheme),
            "got: {err:?}"
        );
    }

    #[tokio::test]
    async fn s3_scheme_without_credentials_errs() {
        let creds = credentials("s3", Value::Null, Value::Null);
        let err = SdkTransfer::default()
            .transfer(&creds, &upload_checkpoint(), &File::new("/data/a.log"))
            .await
            .unwrap_err();

        assert!(
            matches!(transfer_err(&err), TransferErr::MissingS3Credentials),
            "got: {err:?}"
        );
    }

    #[tokio::test]
    async fn s3_transfer_puts_object_to_bucket_name_and_key() {
        let replay = StaticReplayClient::new(vec![ReplayEvent::new(
            s3_req("PUT", S3_PUT_URI),
            s3_resp(200, &[]),
        )]);
        let src = temp_file_with(b"hello world").await;
        let creds = credentials("s3", s3_credentials_json(), Value::Null);

        SdkTransfer::with_http_client(replay.clone())
            .transfer(&creds, &upload_checkpoint(), src.file())
            .await
            .unwrap();

        let requests = replay.actual_requests().collect::<Vec<_>>();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method(), "PUT");
        assert_eq!(requests[0].uri().to_string(), S3_PUT_URI);
        assert_eq!(
            requests[0].headers().get("x-amz-meta-device_id"),
            Some("dvc_1")
        );
        assert!(requests[0]
            .headers()
            .get("authorization")
            .unwrap()
            .contains("Credential=AKIA_TEST/"));
        assert_eq!(
            Some("session"),
            requests[0].headers().get("x-amz-security-token")
        );
    }

    #[tokio::test]
    async fn s3_put_failure_maps_to_executor_err() {
        let replay = StaticReplayClient::new(vec![ReplayEvent::new(
            s3_req("PUT", S3_PUT_URI),
            s3_access_denied_resp(),
        )]);
        let src = temp_file_with(b"hello world").await;
        let creds = credentials("s3", s3_credentials_json(), Value::Null);

        let err = SdkTransfer::with_http_client(replay.clone())
            .transfer(&creds, &upload_checkpoint(), src.file())
            .await
            .unwrap_err();

        assert!(matches!(err, UploadErr::ExecutorErr(_)), "got: {err:?}");
        assert!(!err.is_network_conn_err());
        assert!(!err.is_terminal());
    }

    #[tokio::test]
    async fn s3_default_store_fails_offline_on_missing_file() {
        let creds = credentials("s3", s3_credentials_json(), Value::Null);
        let missing = missing_file();

        let err = SdkTransfer::default()
            .transfer(&creds, &upload_checkpoint(), &missing)
            .await
            .unwrap_err();

        assert!(matches!(err, UploadErr::ExecutorErr(_)), "got: {err:?}");
    }

    #[test]
    fn s3_config_maps_credentials() {
        let creds: S3UploadCredentials = serde_json::from_value(s3_credentials_json()).unwrap();
        let cfg = s3_config(&creds);
        assert_eq!(
            (
                cfg.region.as_str(),
                cfg.creds.access_key_id.as_str(),
                cfg.creds.secret_access_key.as_str(),
                cfg.creds.session_token.as_str(),
            ),
            ("us-east-1", "AKIA_TEST", "secret", "session")
        );
    }

    fn credentials(scheme: &str, s3_creds: Value, gcs: Value) -> UploadCredentials {
        serde_json::from_value(json!({
            "scheme": scheme,
            "s3_credentials": s3_creds,
            "gcs_credentials": gcs,
            "expires_at": "2021-01-01T01:00:00Z"
        }))
        .unwrap()
    }

    fn gcs_credentials_json(access_token: &str) -> Value {
        json!({
            "scheme": "gcs",
            "access_token": access_token,
            "expires_at": "2021-01-01T01:00:00Z"
        })
    }

    fn s3_req(method: &str, uri: &str) -> http::Request<SdkBody> {
        http::Request::builder()
            .method(method)
            .uri(uri)
            .body(SdkBody::empty())
            .unwrap()
    }

    fn s3_resp(status: u16, body: &[u8]) -> http::Response<SdkBody> {
        http::Response::builder()
            .status(status)
            .header("content-length", body.len().to_string())
            .body(SdkBody::from(body.to_vec()))
            .unwrap()
    }

    fn s3_access_denied_resp() -> http::Response<SdkBody> {
        http::Response::builder()
            .status(403)
            .header("content-type", "application/xml")
            .body(SdkBody::from(ACCESS_DENIED_XML.to_string()))
            .unwrap()
    }

    async fn temp_file_with(bytes: &[u8]) -> test_files::TempFile {
        let temp_file = test_files::temp("upload-transfer-test").unwrap();
        files::write_bytes(temp_file.file(), bytes, WriteOptions::OVERWRITE_NONATOMIC)
            .await
            .unwrap();
        temp_file
    }

    fn transfer_err(err: &UploadErr) -> &TransferErr {
        let UploadErr::ExecutorErr(err) = err else {
            panic!("expected ExecutorErr, got: {err:?}");
        };
        err.source
            .downcast_ref::<TransferErr>()
            .unwrap_or_else(|| panic!("expected TransferErr source, got: {:?}", err.source))
    }

    // Preparing a saved or new multipart upload, then resuming it.
    #[path = "transfer_resume_tests.rs"]
    mod resume;
}
