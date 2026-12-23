// standard crates
use std::collections::HashSet;

// internal crates
use crate::filesys::{
    dir::Dir,
    errors::{
        CreateDirErr, CreateTmpDirErr, DeleteDirErr, DirMetadataErr, FileSysErr,
        PathDoesNotExistErr, ReadDirErr, SetDirPermissionsErr, UnknownCurrentDirErr,
        UnknownHomeDirErr,
    },
    file::File,
    path::PathExt,
};
use crate::trace;

// external crates
#[allow(unused_imports)]
use tracing::{debug, error, info, warn};

pub fn home() -> Result<Dir, FileSysErr> {
    std::env::home_dir()
        .map(Dir::new)
        .ok_or_else(|| FileSysErr::UnknownHomeDirErr(UnknownHomeDirErr { trace: trace!() }))
}

pub fn current() -> Result<Dir, FileSysErr> {
    let current_dir = std::env::current_dir().map_err(|err| {
        FileSysErr::UnknownCurrentDirErr(UnknownCurrentDirErr {
            source: Box::new(err),
            trace: trace!(),
        })
    })?;
    Ok(Dir::new(current_dir))
}

pub async fn create_temp(prefix: &str) -> Result<Dir, FileSysErr> {
    let temp_dir = tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .map_err(|err| {
            FileSysErr::CreateTmpDirErr(CreateTmpDirErr {
                source: Box::new(err),
                trace: trace!(),
            })
        })?;
    Ok(Dir::new(temp_dir.keep()))
}

/// Deletes files whose names `kept` doesn't hold, logging failures; a missing `dir` is not created.
pub async fn delete_files_except(dir: &Dir, kept: &HashSet<String>) {
    if !dir.exists() {
        return;
    }
    let listing = match files(dir).await {
        Ok(listing) => listing,
        Err(err) => {
            warn!("failed to list {dir}: {err}");
            return;
        }
    };
    for file in listing {
        if file.name().is_ok_and(|name| kept.contains(name)) {
            continue;
        }
        warn!("deleting {file}, which is not kept");
        crate::filesys::files::delete_or_warn(&file).await;
    }
}

pub async fn files(dir: &Dir) -> Result<Vec<File>, FileSysErr> {
    let mut files = Vec::new();
    let mut entries = tokio::fs::read_dir(dir.path())
        .await
        .map_err(|err| read_dir_err(dir.clone(), err))?;

    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|err| read_dir_err(dir.clone(), err))?
    {
        if entry.path().is_file() {
            files.push(File::new(entry.path()));
        }
    }
    Ok(files)
}

pub async fn is_empty(dir: &Dir) -> Result<bool, FileSysErr> {
    let mut entries = match tokio::fs::read_dir(dir.path()).await {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(read_dir_err(dir.clone(), err)),
    };
    let has_entry = entries
        .next_entry()
        .await
        .map_err(|err| read_dir_err(dir.clone(), err))?;
    Ok(has_entry.is_none())
}

pub async fn delete_if_empty_recursive(dir: &Dir) -> Result<(), FileSysErr> {
    struct Item {
        dir: Dir,
        seen_before: bool,
    }

    let mut queue = vec![Item {
        dir: dir.clone(),
        seen_before: false,
    }];

    while let Some(item) = queue.pop() {
        match tokio::fs::remove_dir(item.dir.path()).await {
            Ok(()) => continue,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) if is_not_empty_err(&err) => {}
            Err(err) => return Err(delete_dir_err(item.dir.clone(), err)),
        }

        if item.seen_before {
            continue;
        }

        queue.push(Item {
            dir: item.dir.clone(),
            seen_before: true,
        });
        for subdir in subdirs(&item.dir).await? {
            queue.push(Item {
                dir: subdir,
                seen_before: false,
            });
        }
    }

    match tokio::fs::remove_dir(dir.path()).await {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) if is_not_empty_err(&err) => {}
        Err(err) => return Err(delete_dir_err(dir.clone(), err)),
    }
    Ok(())
}

pub async fn subdirs(dir: &Dir) -> Result<Vec<Dir>, FileSysErr> {
    let mut dirs = Vec::new();
    let mut entries = tokio::fs::read_dir(dir.path())
        .await
        .map_err(|err| read_dir_err(dir.clone(), err))?;

    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|err| read_dir_err(dir.clone(), err))?
    {
        if entry.path().is_dir() {
            dirs.push(Dir::new(entry.path()));
        }
    }
    Ok(dirs)
}

fn is_not_empty_err(err: &std::io::Error) -> bool {
    err.kind() == std::io::ErrorKind::DirectoryNotEmpty
}

pub async fn set_permissions(
    dir: &Dir,
    permissions: std::fs::Permissions,
) -> Result<(), FileSysErr> {
    tokio::fs::set_permissions(dir.path(), permissions)
        .await
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                FileSysErr::PathDoesNotExistErr(PathDoesNotExistErr {
                    path: dir.path().clone(),
                    trace: trace!(),
                })
            } else {
                FileSysErr::SetDirPermissionsErr(SetDirPermissionsErr {
                    source: Box::new(err),
                    dir: dir.clone(),
                    trace: trace!(),
                })
            }
        })?;
    Ok(())
}

pub async fn permissions(dir: &Dir) -> Result<std::fs::Permissions, FileSysErr> {
    Ok(metadata(dir).await?.permissions())
}

async fn metadata(dir: &Dir) -> Result<std::fs::Metadata, FileSysErr> {
    tokio::fs::metadata(dir.path()).await.map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            FileSysErr::PathDoesNotExistErr(PathDoesNotExistErr {
                path: dir.path().clone(),
                trace: trace!(),
            })
        } else {
            FileSysErr::DirMetadataErr(DirMetadataErr {
                dir: dir.clone(),
                source: Box::new(err),
                trace: trace!(),
            })
        }
    })
}

/// Alias for [`create`].
pub async fn create_if_absent(dir: &Dir) -> Result<(), FileSysErr> {
    create(dir).await
}

/// Creates missing parents too; an existing directory is a no-op.
pub async fn create(dir: &Dir) -> Result<(), FileSysErr> {
    tokio::fs::create_dir_all(dir.path())
        .await
        .map_err(|err| create_dir_err(dir.clone(), err))?;
    Ok(())
}

/// Delete a directory and all its contents
pub async fn delete(dir: &Dir) -> Result<(), FileSysErr> {
    match tokio::fs::remove_dir_all(dir.path()).await {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(delete_dir_err(dir.clone(), err)),
    }
}

fn read_dir_err(dir: Dir, err: std::io::Error) -> FileSysErr {
    FileSysErr::ReadDirErr(ReadDirErr {
        source: Box::new(err),
        dir,
        trace: trace!(),
    })
}

fn create_dir_err(dir: Dir, err: std::io::Error) -> FileSysErr {
    FileSysErr::CreateDirErr(CreateDirErr {
        source: Box::new(err),
        dir,
        trace: trace!(),
    })
}

fn delete_dir_err(dir: Dir, err: std::io::Error) -> FileSysErr {
    FileSysErr::DeleteDirErr(DeleteDirErr {
        source: Box::new(err),
        dir,
        trace: trace!(),
    })
}

#[cfg(test)]
mod tests {
    // internal crates
    use super::*;
    use crate::test_utils::filesys::dirs::temp;

    // ================================ temp ================================= //
    #[test]
    fn temp_dir_exists_until_guard_drops() {
        let tmp = temp("testing").unwrap();

        let path = tmp.path().clone();
        assert!(path.exists());

        assert_eq!(tmp.path(), &path);
        let subdir = tmp.subdir("child");
        assert_eq!(subdir.path(), &path.join("child"));

        assert_eq!(tmp.dir().path(), &path);
        assert_eq!(tmp.to_dir().path(), &path);

        drop(tmp);
        assert!(!path.exists());
    }
}
