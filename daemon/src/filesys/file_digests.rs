// standard crates
use std::fmt::Write as _;

// internal crates
use crate::filesys::{errors::*, file::File, path::PathExt};
use crate::trace;

// external crates
use aws_lc_rs::digest;
use crc_fast::CrcAlgorithm;
use tokio::fs::File as TokioFile;
use tokio::io::AsyncReadExt;

#[derive(Debug)]
pub struct FileDigests {
    pub sha256: String,
    pub crc32c: u32,
}

/// Returns `sha256:<lowercase-hex>`, streaming the file so memory use stays constant.
pub async fn sha256(file: &File) -> Result<String, FileSysErr> {
    let mut hasher = digest::Context::new(&digest::SHA256);
    read_chunks(file, |chunk| hasher.update(chunk)).await?;
    Ok(format_sha256(hasher.finish().as_ref()))
}

/// Computes both digests in one read.
pub async fn sha256_and_crc32c(file: &File) -> Result<FileDigests, FileSysErr> {
    let mut hasher = digest::Context::new(&digest::SHA256);
    let mut crc32c = crc_fast::Digest::new(CrcAlgorithm::Crc32Iscsi);
    read_chunks(file, |chunk| {
        hasher.update(chunk);
        crc32c.update(chunk);
    })
    .await?;
    Ok(FileDigests {
        sha256: format_sha256(hasher.finish().as_ref()),
        crc32c: crc32c.finalize() as u32,
    })
}

fn format_sha256(digest: &[u8]) -> String {
    let mut out = String::with_capacity("sha256:".len() + digest.len() * 2);
    out.push_str("sha256:");
    for b in digest {
        let _ = write!(out, "{b:02x}");
    }
    out
}

async fn read_chunks(file: &File, mut on_chunk: impl FnMut(&[u8])) -> Result<(), FileSysErr> {
    let mut tokio_file = TokioFile::open(file.path())
        .await
        .map_err(|err| map_io_err_for_open(err, file))?;

    let mut buf = Vec::with_capacity(8 * 1024);
    loop {
        buf.clear();
        let bytes_read = tokio_file.read_buf(&mut buf).await.map_err(|err| {
            FileSysErr::ReadFileErr(ReadFileErr {
                source: Box::new(err),
                file: file.clone(),
                trace: trace!(),
            })
        })?;
        if bytes_read == 0 {
            break;
        }
        on_chunk(&buf);
    }
    Ok(())
}
