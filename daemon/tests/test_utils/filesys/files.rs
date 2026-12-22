// internal crates
use miru_daemon::filesys::{
    dirs,
    errors::{CreateTmpFileErr, FileSysErr},
    files::{delete, write_string},
    Dir, File, PathExt, WriteOptions,
};
use miru_daemon::trace;

/// RAII temp file. Owns a `tempfile::NamedTempFile` (Drop deletes the
/// file) plus our `File` handle; the file lives exactly as long as this value.
#[derive(Debug)]
pub struct TempFile {
    _guard: tempfile::NamedTempFile,
    file: File,
}

impl TempFile {
    pub(crate) fn file(&self) -> &File {
        &self.file
    }

    /// Owned `File` to move into a longer-lived owner; valid only while `self` lives.
    pub fn to_file(&self) -> File {
        self.file.clone()
    }
}

impl std::ops::Deref for TempFile {
    type Target = File;
    fn deref(&self) -> &File {
        &self.file
    }
}

pub(crate) fn temp(prefix: &str) -> Result<TempFile, FileSysErr> {
    let guard = tempfile::Builder::new()
        .prefix(prefix)
        .tempfile()
        .map_err(|e| {
            FileSysErr::CreateTmpFileErr(CreateTmpFileErr {
                source: Box::new(e),
                trace: trace!(),
            })
        })?;
    let file = File::new(guard.path().to_path_buf());
    Ok(TempFile {
        _guard: guard,
        file,
    })
}

pub(crate) async fn seed(file: &File, contents: &str) {
    write_string(file, contents, WriteOptions::OVERWRITE_ATOMIC)
        .await
        .unwrap();
}

pub async fn block_with_dir(file: &File) {
    delete(file).await.unwrap();
    dirs::create(&Dir::new(file.path().clone())).await.unwrap();
}
