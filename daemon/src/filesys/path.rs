// standard crates
use std::{
    env,
    path::{Component, Path, PathBuf},
};

// internal crates
use crate::filesys::errors::{
    FileSysErr, PathDoesNotExistErr, PathExistenceErr, PathExistsErr, UnknownCurrentDirErr,
};
use crate::trace;

pub trait PathExt {
    fn path(&self) -> &PathBuf;

    fn abs_path(&self) -> Result<PathBuf, FileSysErr> {
        let path = match self.path().is_absolute() {
            true => self.path().clone(),
            false => {
                let current_dir = env::current_dir().map_err(|err| {
                    FileSysErr::UnknownCurrentDirErr(UnknownCurrentDirErr {
                        source: Box::new(err),
                        trace: trace!(),
                    })
                })?;
                current_dir.join(self.path())
            }
        };
        Ok(clean(path))
    }

    fn exists(&self) -> bool {
        self.path().exists()
    }

    fn try_exists(&self) -> Result<bool, FileSysErr> {
        self.path().try_exists().map_err(|err| {
            FileSysErr::PathExistenceErr(PathExistenceErr {
                path: self.path().clone(),
                source: Box::new(err),
                trace: trace!(),
            })
        })
    }

    fn assert_exists(&self) -> Result<(), FileSysErr> {
        if !self.exists() {
            return Err(FileSysErr::PathDoesNotExistErr(PathDoesNotExistErr {
                path: self.path().clone(),
                trace: trace!(),
            }));
        }
        Ok(())
    }

    fn assert_doesnt_exist(&self) -> Result<(), FileSysErr> {
        if self.exists() {
            return Err(FileSysErr::PathExistsErr(PathExistsErr {
                path: self.path().clone(),
                trace: trace!(),
            }));
        }
        Ok(())
    }
}

// From https://github.com/danreeves/path-clean/blob/3876d7cb5367997bcda17ce165bf69c4f434cb93/src/lib.rs#L57
/// Resolves `..` lexically, without following symlinks; an empty result becomes `.`.
pub fn clean<P>(path: P) -> PathBuf
where
    P: AsRef<Path>,
{
    let mut abs_path = Vec::new();

    for comp in path.as_ref().components() {
        match (comp, abs_path.last()) {
            (Component::CurDir, _) => (),
            (Component::ParentDir, Some(Component::RootDir)) => (),
            (Component::ParentDir, Some(Component::Normal(_))) => {
                abs_path.pop();
            }
            (comp, _) => abs_path.push(comp),
        }
    }

    if !abs_path.is_empty() {
        abs_path.iter().collect()
    } else {
        PathBuf::from(".")
    }
}
