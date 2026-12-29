// internal crates
use crate::s3::{
    errors,
    errors::NoSuchUploadErr,
    sdk,
    store::{WriteOutcome, PART_SIZE},
    Metadata, Object, S3Err, Source, Store,
};

// external crates
use aws_sdk_s3::operation::list_parts::ListPartsOutput;
use aws_sdk_s3::types::{CompletedMultipartUpload, CompletedPart};

type UploadID = String;
type PartNumber = i32;

// S3-defined part sized limits. These are hard limits which we cannot bypass.
const MIN_PART_SIZE: u64 = 5 * 1024 * 1024; // 5 MiB
const MAX_PARTS: u64 = 10_000; // 10,000 parts

impl Store {
    /// Aborts, best effort, on failure or when the object already exists, to avoid orphaned parts.
    pub async fn put_multipart(
        &self,
        src: Source,
        dst: &Object,
        metadata: &Metadata,
    ) -> Result<(), S3Err> {
        let upload_id = self.create_multipart_upload(dst, metadata).await?;

        let written = self.exec_multipart_upload(&src, dst, &upload_id).await;
        if !matches!(written, Ok(WriteOutcome::Created)) {
            let _ = self.abort_multipart_upload(dst, &upload_id).await;
        }
        written.map(|_| ())
    }

    /// Never aborts on failure, so it is safe to retry; needs the original file bytes and part size.
    pub async fn resume_multipart_upload(
        &self,
        src: Source,
        dst: &Object,
        upload_id: &str,
    ) -> Result<(), S3Err> {
        let landed = self.list_parts(dst, upload_id).await?;
        let parts = self.upload_parts(&src, dst, upload_id, &landed).await?;
        let written = self
            .complete_multipart_upload(dst, upload_id, &parts)
            .await?;
        if matches!(written, WriteOutcome::AlreadyExists) {
            let _ = self.abort_multipart_upload(dst, upload_id).await;
        }
        Ok(())
    }

    /// False once the upload is completed or aborted.
    pub async fn has_multipart_upload(&self, dst: &Object, upload_id: &str) -> Result<bool, S3Err> {
        let page = self.list_parts_page(dst, upload_id, None).await?;
        Ok(page.is_some())
    }

    async fn list_parts(
        &self,
        obj: &Object,
        upload_id: &str,
    ) -> Result<std::collections::HashMap<PartNumber, CompletedPart>, S3Err> {
        let mut parts: std::collections::HashMap<PartNumber, CompletedPart> =
            std::collections::HashMap::new();
        let mut marker: Option<String> = None;

        loop {
            let Some(page) = self
                .list_parts_page(obj, upload_id, marker.as_deref())
                .await?
            else {
                return Err(S3Err::NoSuchUploadErr(NoSuchUploadErr {
                    object: obj.clone(),
                    upload_id: upload_id.to_string(),
                    trace: crate::trace!(),
                }));
            };

            for part in page.parts() {
                let (Some(number), Some(etag)) = (part.part_number(), part.e_tag()) else {
                    continue;
                };
                parts.insert(
                    number,
                    CompletedPart::builder()
                        .part_number(number)
                        .e_tag(etag)
                        .build(),
                );
            }

            match page.next_part_number_marker() {
                Some(next) if page.is_truncated() == Some(true) => marker = Some(next.to_string()),
                _ => return Ok(parts),
            }
        }
    }

    async fn list_parts_page(
        &self,
        obj: &Object,
        upload_id: &str,
        marker: Option<&str>,
    ) -> Result<Option<ListPartsOutput>, S3Err> {
        let mut req = self
            .client
            .list_parts()
            .bucket(&obj.bucket)
            .key(&obj.key)
            .upload_id(upload_id);
        if let Some(marker) = marker {
            req = req.part_number_marker(marker);
        }

        match req.send().await {
            Ok(page) => Ok(Some(page)),
            Err(err) if errors::is_not_found(&err) => Ok(None),
            Err(err) => Err(errors::map_sdk_err("list_parts", obj, err)),
        }
    }

    /// Starts a multipart upload and returns its `upload_id`.
    pub async fn create_multipart_upload(
        &self,
        dst: &Object,
        metadata: &Metadata,
    ) -> Result<UploadID, S3Err> {
        let created = self
            .client
            .create_multipart_upload()
            .bucket(&dst.bucket)
            .key(&dst.key)
            .set_metadata((!metadata.is_empty()).then(|| metadata.clone()))
            .send()
            .await
            .map_err(|err| errors::map_sdk_err("create_multipart_upload", dst, err))?;
        let upload_id = created
            .upload_id()
            .ok_or_else(|| {
                errors::missing_response_field("create_multipart_upload", dst, "an upload id")
            })?
            .to_string();
        Ok(upload_id)
    }

    async fn exec_multipart_upload(
        &self,
        src: &Source,
        dst: &Object,
        upload_id: &str,
    ) -> Result<WriteOutcome, S3Err> {
        let parts = self
            .upload_parts(src, dst, upload_id, &std::collections::HashMap::new())
            .await?;
        self.complete_multipart_upload(dst, upload_id, &parts).await
    }

    async fn upload_parts(
        &self,
        src: &Source,
        dst: &Object,
        upload_id: &str,
        landed: &std::collections::HashMap<PartNumber, CompletedPart>,
    ) -> Result<Vec<CompletedPart>, S3Err> {
        let mut parts: Vec<CompletedPart> = Vec::new();
        for (part_number, offset, len) in Self::part_plan(src.size) {
            let part = match landed.get(&part_number) {
                Some(existing) => existing.clone(),
                None => {
                    self.upload_part(src, dst, upload_id, part_number, offset, len)
                        .await?
                }
            };
            parts.push(part);
        }
        Ok(parts)
    }

    fn part_plan(size: u64) -> Vec<(PartNumber, u64, u64)> {
        let part_size = Self::part_size_for(size);
        let mut plan = Vec::new();
        let mut offset: u64 = 0;
        let mut part_number: PartNumber = 1;

        while offset < size {
            let len = part_size.min(size - offset);
            plan.push((part_number, offset, len));
            offset += len;
            part_number += 1;
        }

        plan
    }

    pub(crate) fn part_size_for(size: u64) -> u64 {
        if size.div_ceil(PART_SIZE) <= MAX_PARTS {
            PART_SIZE
        } else {
            size.div_ceil(MAX_PARTS).max(MIN_PART_SIZE)
        }
    }

    async fn upload_part(
        &self,
        src: &Source,
        dst: &Object,
        upload_id: &str,
        part_number: PartNumber,
        offset: u64,
        len: u64,
    ) -> Result<CompletedPart, S3Err> {
        let body = self.body(src, "upload_part", dst, offset, len).await?;

        let output = self
            .client
            .upload_part()
            .bucket(&dst.bucket)
            .key(&dst.key)
            .upload_id(upload_id)
            .part_number(part_number)
            .body(body.stream)
            .set_content_md5(body.content_md5)
            .customize()
            .config_override(sdk::timeout(sdk::upload_timeout(len)))
            .send()
            .await
            .map_err(|err| errors::map_sdk_err("upload_part", dst, err))?;

        let etag = output
            .e_tag()
            .ok_or_else(|| errors::missing_response_field("upload_part", dst, "an etag"))?;
        Ok(CompletedPart::builder()
            .part_number(part_number)
            .e_tag(etag)
            .build())
    }

    async fn complete_multipart_upload(
        &self,
        obj: &Object,
        upload_id: &str,
        parts: &[CompletedPart],
    ) -> Result<WriteOutcome, S3Err> {
        let completed = CompletedMultipartUpload::builder()
            .set_parts(Some(parts.to_vec()))
            .build();
        let result = self
            .client
            .complete_multipart_upload()
            .bucket(&obj.bucket)
            .key(&obj.key)
            .upload_id(upload_id)
            .multipart_upload(completed)
            .if_none_match("*")
            .customize()
            .config_override(sdk::timeout(sdk::COMPLETE_TIMEOUT))
            .send()
            .await
            .map(|_| ());
        Self::finish_write("complete_multipart_upload", obj, result)
    }

    async fn abort_multipart_upload(&self, obj: &Object, upload_id: &str) -> Result<(), S3Err> {
        self.client
            .abort_multipart_upload()
            .bucket(&obj.bucket)
            .key(&obj.key)
            .upload_id(upload_id)
            .customize()
            .config_override(sdk::timeout(sdk::ABORT_TIMEOUT))
            .send()
            .await
            .map_err(|err| errors::map_sdk_err("abort_multipart_upload", obj, err))?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "multipart_tests.rs"]
mod tests;
