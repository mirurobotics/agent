// internal crates
use crate::errors::Trace;
use crate::filesys::dir::Dir;

#[derive(Debug, thiserror::Error)]
#[error("unable to find home directory")]
pub struct UnknownHomeDirErr {
    pub trace: Box<Trace>,
}

impl crate::errors::Error for UnknownHomeDirErr {}

#[derive(Debug, thiserror::Error)]
#[error("invalid directory name: {name}")]
pub struct InvalidDirNameErr {
    pub name: String,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for InvalidDirNameErr {}

#[derive(Debug, thiserror::Error)]
#[error("unable to determine directory name for directory path: {dir}")]
pub struct UnknownDirNameErr {
    pub dir: Dir,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for UnknownDirNameErr {}

#[derive(Debug, thiserror::Error)]
#[error("unable to determine parent directory for directory: {dir}")]
pub struct UnknownParentDirForDirErr {
    pub dir: Dir,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for UnknownParentDirForDirErr {}

#[derive(Debug, thiserror::Error)]
#[error("failed to read directory: {dir}")]
pub struct ReadDirErr {
    pub dir: Dir,
    pub source: Box<std::io::Error>,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for ReadDirErr {}

#[derive(Debug, thiserror::Error)]
#[error("failed to create directory '{dir}': {source}")]
pub struct CreateDirErr {
    pub source: Box<std::io::Error>,
    pub dir: Dir,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for CreateDirErr {}

#[derive(Debug, thiserror::Error)]
#[error("failed to create temporary directory: {source}")]
pub struct CreateTmpDirErr {
    pub source: Box<std::io::Error>,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for CreateTmpDirErr {}

#[derive(Debug, thiserror::Error)]
#[error("failed to delete directory '{dir}': {source}")]
pub struct DeleteDirErr {
    pub source: Box<std::io::Error>,
    pub dir: Dir,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for DeleteDirErr {}

#[derive(Debug, thiserror::Error)]
#[error("failed to extract metadata for directory '{dir}': {source}")]
pub struct DirMetadataErr {
    pub dir: Dir,
    pub source: Box<std::io::Error>,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for DirMetadataErr {}

#[derive(Debug, thiserror::Error)]
#[error("failed to set permissions on directory '{dir}': {source}")]
pub struct SetDirPermissionsErr {
    pub dir: Dir,
    pub source: Box<std::io::Error>,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for SetDirPermissionsErr {}

#[derive(Debug, thiserror::Error)]
#[error("failed to determine current directory: {source}")]
pub struct UnknownCurrentDirErr {
    pub source: Box<std::io::Error>,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for UnknownCurrentDirErr {}
