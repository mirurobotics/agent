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
#[path = "transfer_tests.rs"]
mod tests;
