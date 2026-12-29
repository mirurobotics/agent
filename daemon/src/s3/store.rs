// standard crates
use std::collections::HashMap;

// internal crates
use crate::filesys::{file::File, path::PathExt};
use crate::s3::{errors, errors::ObjectNotFoundErr, sdk, S3Err, Source};
use crate::trace;

// external crates
use aws_sdk_s3::error::{ProvideErrorMetadata, SdkError};
use aws_sdk_s3::primitives::ByteStream;
use aws_sdk_s3::Client;
use tokio::io::AsyncWriteExt;

// S3's multipart part-size floor is 5 MiB.
pub(crate) const PART_SIZE: u64 = 8 * 1024 * 1024; // 8 MiB

#[derive(Debug)]
pub(super) enum WriteOutcome {
    Created,
    AlreadyExists,
}

pub(super) struct UploadBody {
    pub(super) stream: ByteStream,
    pub(super) content_md5: Option<String>,
}

pub type MetadataKey = String;
pub type Metadata = HashMap<MetadataKey, String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Object {
    pub bucket: String,
    pub key: String,
}

impl std::fmt::Display for Object {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "s3://{}/{}", self.bucket, self.key)
    }
}

/// What a [`Store`] is built from.
pub struct Options {
    /// From [`aws::config`](crate::s3::aws::config) or [`gcs::config`](crate::s3::gcs::config).
    pub config: aws_sdk_s3::Config,
    /// Sends a computed `Content-MD5`, since the GCS client turns the SDK's checksums off.
    pub gcs: bool,
}

pub struct Store {
    pub(super) client: Client,
    gcs: bool,
}

impl Store {
    /// No network I/O happens here.
    pub fn new(opts: Options) -> Self {
        Self {
            client: Client::from_conf(opts.config),
            gcs: opts.gcs,
        }
    }

    /// Never overwrites: an existing object counts as written.
    pub async fn put(&self, src: File, dst: &Object, metadata: &Metadata) -> Result<(), S3Err> {
        let src = Source::open(src, dst).await?;
        if src.size > PART_SIZE {
            self.put_multipart(src, dst, metadata).await
        } else {
            self.put_singlepart(src, dst, metadata).await
        }
    }

    /// Uploads `src` as a single `PutObject`, streamed from the file.
    pub async fn put_singlepart(
        &self,
        src: Source,
        dst: &Object,
        metadata: &Metadata,
    ) -> Result<(), S3Err> {
        let body = self.body(&src, "put_object", dst, 0, src.size).await?;
        let result = self
            .client
            .put_object()
            .bucket(&dst.bucket)
            .key(&dst.key)
            .body(body.stream)
            .set_content_md5(body.content_md5)
            .set_metadata((!metadata.is_empty()).then(|| metadata.clone()))
            .if_none_match("*")
            .customize()
            .config_override(sdk::timeout(sdk::upload_timeout(src.size)))
            .send()
            .await
            .map(|_| ());
        Self::finish_write("put_object", dst, result).map(|_| ())
    }

    pub(super) async fn body(
        &self,
        src: &Source,
        operation: &str,
        dst: &Object,
        offset: u64,
        len: u64,
    ) -> Result<UploadBody, S3Err> {
        let content_md5 = if self.gcs {
            Some(src.content_md5(operation, dst, offset, len).await?)
        } else {
            None
        };
        let stream = src.read(operation, dst, offset, len).await?;
        Ok(UploadBody {
            stream,
            content_md5,
        })
    }

    // A failed precondition counts as done only because the control plane gives each object key to
    // one upload.
    pub(super) fn finish_write<E>(
        operation: &str,
        dst: &Object,
        result: Result<(), SdkError<E>>,
    ) -> Result<WriteOutcome, S3Err>
    where
        E: ProvideErrorMetadata + std::error::Error + 'static,
    {
        match result {
            Ok(()) => Ok(WriteOutcome::Created),
            Err(err) if errors::is_precondition_failed(&err) => {
                tracing::info!("upload: {dst} already exists, so an earlier {operation} landed");
                Ok(WriteOutcome::AlreadyExists)
            }
            Err(err) => Err(errors::map_sdk_err(operation, dst, err)),
        }
    }

    /// A missing object is [`S3Err::ObjectNotFoundErr`]; the body is never collected into memory.
    pub async fn get(&self, src: &Object, dest: &File) -> Result<(), S3Err> {
        let output = match self
            .client
            .get_object()
            .bucket(&src.bucket)
            .key(&src.key)
            .send()
            .await
        {
            Ok(output) => output,
            Err(err) => {
                if errors::is_not_found(&err) {
                    return Err(S3Err::ObjectNotFoundErr(ObjectNotFoundErr {
                        object: src.clone(),
                        trace: trace!(),
                    }));
                }
                return Err(errors::map_sdk_err("get_object", src, err));
            }
        };

        Self::write_body(output.body, src, dest).await
    }

    async fn write_body(mut body: ByteStream, src: &Object, dest: &File) -> Result<(), S3Err> {
        let file = tokio::fs::File::create(dest.path())
            .await
            .map_err(|err| errors::map_body_io_err("get_object", src, dest, err))?;
        // lint:allow(funccomment) — an unbuffered tokio File dispatches a blocking task per write
        let mut writer = tokio::io::BufWriter::with_capacity(512 * 1024, file);
        while let Some(chunk) = body.next().await {
            let chunk = chunk.map_err(|err| errors::map_body_read_err("get_object", src, &err))?;
            writer
                .write_all(&chunk)
                .await
                .map_err(|err| errors::map_body_io_err("get_object", src, dest, err))?;
        }
        writer
            .flush()
            .await
            .map_err(|err| errors::map_body_io_err("get_object", src, dest, err))?;
        let file = writer.into_inner();
        file.sync_data()
            .await
            .map_err(|err| errors::map_body_io_err("get_object", src, dest, err))?;
        Ok(())
    }

    /// Deleting a missing key succeeds.
    pub async fn delete(&self, obj: &Object) -> Result<(), S3Err> {
        self.client
            .delete_object()
            .bucket(&obj.bucket)
            .key(&obj.key)
            .send()
            .await
            .map_err(|err| errors::map_sdk_err("delete_object", obj, err))?;
        Ok(())
    }

    pub async fn exists(&self, obj: &Object) -> Result<bool, S3Err> {
        match self
            .client
            .head_object()
            .bucket(&obj.bucket)
            .key(&obj.key)
            .send()
            .await
        {
            Ok(_) => Ok(true),
            Err(err) => {
                if errors::is_not_found(&err) {
                    Ok(false)
                } else {
                    Err(errors::map_sdk_err("head_object", obj, err))
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
pub(super) mod tests;
