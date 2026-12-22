// internal crates
use miru_daemon::filesys::{
    errors::{CreateTmpDirErr, FileSysErr},
    files::write_string,
    Dir, File, PathExt, WriteOptions,
};
use miru_daemon::trace;

/// RAII temp directory. Owns a `tempfile::TempDir` (Drop deletes the
/// dir) plus our `Dir` handle; the directory lives exactly as long as this value.
#[derive(Debug)]
pub struct TempDir {
    _guard: tempfile::TempDir,
    dir: Dir,
}

impl TempDir {
    pub(crate) fn dir(&self) -> &Dir {
        &self.dir
    }

    pub(crate) fn to_dir(&self) -> Dir {
        self.dir.clone()
    }
}

impl std::ops::Deref for TempDir {
    type Target = Dir;
    fn deref(&self) -> &Dir {
        &self.dir
    }
}

pub(crate) fn temp(prefix: &str) -> Result<TempDir, FileSysErr> {
    let guard = tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .map_err(|e| {
            FileSysErr::CreateTmpDirErr(CreateTmpDirErr {
                source: Box::new(e),
                trace: trace!(),
            })
        })?;
    let dir = Dir::new(guard.path().to_path_buf());
    Ok(TempDir { _guard: guard, dir })
}

pub async fn block_with_file(dir: &Dir) {
    let blocker = File::new(dir.path().clone());
    write_string(&blocker, "not a dir", WriteOptions::OVERWRITE_ATOMIC)
        .await
        .unwrap();
}
