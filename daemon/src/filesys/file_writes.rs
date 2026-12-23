// standard crates
use std::io::Write;

// internal crates
use crate::filesys::{
    dirs, errors::*, file::File, files::map_io_err_for_open, path::PathExt, Atomic, Overwrite,
    WriteOptions,
};
use crate::trace;

// external crates
use atomicwrites::{AllowOverwrite, AtomicFile, DisallowOverwrite};
use tokio::io::AsyncWriteExt;

pub async fn append_bytes(
    file: &File,
    buf: &[u8],
    opts: crate::filesys::AppendOptions,
) -> Result<(), FileSysErr> {
    dirs::create_if_absent(&file.parent()?).await?;
    let mut tokio_file = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file.path())
        .await
        .map_err(|err| map_io_err_for_open(err, file))?;
    tokio_file.write_all(buf).await.map_err(|err| {
        FileSysErr::WriteFileErr(WriteFileErr {
            source: Box::new(err),
            file: file.clone(),
            trace: trace!(),
        })
    })?;
    if opts.sync == crate::filesys::Sync::Yes {
        tokio_file.sync_data().await.map_err(|err| {
            FileSysErr::WriteFileErr(WriteFileErr {
                source: Box::new(err),
                file: file.clone(),
                trace: trace!(),
            })
        })?;
    }
    Ok(())
}

pub async fn write_string(file: &File, text: &str, opts: WriteOptions) -> Result<(), FileSysErr> {
    write_bytes(file, text.as_bytes(), opts).await
}

pub async fn write_json<T: serde::Serialize>(
    file: &File,
    obj: &T,
    opts: WriteOptions,
) -> Result<(), FileSysErr> {
    let json_bytes = serde_json::to_vec_pretty(obj).map_err(|err| {
        FileSysErr::ParseJSONErr(ParseJSONErr {
            source: Box::new(err),
            file: file.clone(),
            trace: trace!(),
        })
    })?;

    write_bytes(file, &json_bytes, opts).await
}

pub async fn write_bytes(file: &File, buf: &[u8], opts: WriteOptions) -> Result<(), FileSysErr> {
    dirs::create_if_absent(&file.parent()?).await?;

    if opts.atomic == Atomic::Yes {
        write_bytes_atomic(file, buf, opts)
    } else {
        write_bytes_direct(file, buf, opts).await
    }
}

fn write_bytes_atomic(file: &File, buf: &[u8], opts: WriteOptions) -> Result<(), FileSysErr> {
    let atomic_file = match opts.overwrite {
        Overwrite::Allow => AtomicFile::new(file.path(), AllowOverwrite),
        Overwrite::Deny => AtomicFile::new(file.path(), DisallowOverwrite),
    };
    let write_res = match mode_open_options(opts.mode) {
        Some(open_opts) => {
            atomic_file.write_with_options(|tmp_file| tmp_file.write_all(buf), open_opts)
        }
        None => atomic_file.write(|tmp_file| tmp_file.write_all(buf)),
    };
    let io_err: Result<(), std::io::Error> = write_res.map_err(|err| err.into());
    io_err.map_err(|err| {
        if err.kind() == std::io::ErrorKind::AlreadyExists {
            FileSysErr::InvalidFileOverwriteErr(InvalidFileOverwriteErr {
                file: file.clone(),
                overwrite: opts.overwrite,
                trace: trace!(),
            })
        } else {
            FileSysErr::AtomicWriteFileErr(AtomicWriteFileErr {
                source: Box::new(err),
                file: file.clone(),
                trace: trace!(),
            })
        }
    })
}

// File mode bits are a Unix concept: on Windows they carry no meaning and
// permissions are governed by NTFS ACLs inherited from the parent directory
// (set up by the installer). `mode_open_options` and `apply_mode` localize that
// platform difference so the write paths stay platform-agnostic.
#[cfg(unix)]
fn mode_open_options(mode: Option<u32>) -> Option<std::fs::OpenOptions> {
    use std::os::unix::fs::OpenOptionsExt;
    mode.map(|mode| {
        let mut open_opts = std::fs::OpenOptions::new();
        open_opts.write(true).create(true).truncate(true).mode(mode);
        open_opts
    })
}

#[cfg(windows)]
fn mode_open_options(_mode: Option<u32>) -> Option<std::fs::OpenOptions> {
    None
}

async fn write_bytes_direct(file: &File, buf: &[u8], opts: WriteOptions) -> Result<(), FileSysErr> {
    let mut open_opts = tokio::fs::OpenOptions::new();
    match opts.overwrite {
        Overwrite::Deny => open_opts.write(true).create_new(true),
        Overwrite::Allow => open_opts.write(true).create(true).truncate(true),
    };
    apply_mode(&mut open_opts, opts.mode);
    let mut tokio_file = open_opts
        .open(file.path())
        .await
        .map_err(|err| map_io_err_for_create(err, file, opts.overwrite))?;
    tokio_file.write_all(buf).await.map_err(|err| {
        FileSysErr::WriteFileErr(WriteFileErr {
            source: Box::new(err),
            file: file.clone(),
            trace: trace!(),
        })
    })?;
    tokio_file.flush().await.map_err(|err| {
        FileSysErr::WriteFileErr(WriteFileErr {
            source: Box::new(err),
            file: file.clone(),
            trace: trace!(),
        })
    })
}

#[cfg(unix)]
fn apply_mode(open_opts: &mut tokio::fs::OpenOptions, mode: Option<u32>) {
    if let Some(mode) = mode {
        open_opts.mode(mode);
    }
}

#[cfg(windows)]
fn apply_mode(_open_opts: &mut tokio::fs::OpenOptions, _mode: Option<u32>) {}

fn map_io_err_for_create(err: std::io::Error, file: &File, overwrite: Overwrite) -> FileSysErr {
    if err.kind() == std::io::ErrorKind::AlreadyExists {
        FileSysErr::InvalidFileOverwriteErr(InvalidFileOverwriteErr {
            file: file.clone(),
            overwrite,
            trace: trace!(),
        })
    } else {
        FileSysErr::OpenFileErr(OpenFileErr {
            source: Box::new(err),
            file: file.clone(),
            trace: trace!(),
        })
    }
}
