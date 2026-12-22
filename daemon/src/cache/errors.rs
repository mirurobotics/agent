// internal crates
use crate::errors::Trace;
use crate::filesys;

#[derive(Debug, thiserror::Error)]
#[error("unable to find cache element: {msg}")]
pub struct CacheElementNotFound {
    pub msg: String,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for CacheElementNotFound {
    fn code(&self) -> crate::errors::Code {
        crate::errors::Code::ResourceNotFound
    }
    fn http_status(&self) -> crate::errors::HTTPCode {
        crate::errors::HTTPCode::NOT_FOUND
    }
}

#[derive(Debug, thiserror::Error)]
#[error("expected to find {expected_count} elements when filtering by '{filter_name}' but found {actual_count}")]
pub struct FoundTooManyCacheElements {
    pub expected_count: usize,
    pub actual_count: usize,
    pub filter_name: String,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for FoundTooManyCacheElements {}

#[derive(Debug, thiserror::Error)]
#[error("cannot overwrite cache element: {key}")]
pub struct CannotOverwriteCacheElement {
    pub key: String,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for CannotOverwriteCacheElement {}

#[derive(Debug, thiserror::Error)]
#[error("failed to send actor message: {source:?}")]
pub struct SendActorMessageErr {
    #[source]
    pub source: Box<dyn std::error::Error + Send + Sync>,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for SendActorMessageErr {}

#[derive(Debug, thiserror::Error)]
#[error("failed to receive actor message: {source}")]
pub struct ReceiveActorMessageErr {
    #[source]
    pub source: Box<dyn std::error::Error + Send + Sync>,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for ReceiveActorMessageErr {}

#[derive(Debug, thiserror::Error)]
pub enum CacheErr {
    #[error(transparent)]
    CacheElementNotFound(CacheElementNotFound),
    #[error(transparent)]
    CannotOverwriteCacheElement(CannotOverwriteCacheElement),
    #[error(transparent)]
    FileSysErr(filesys::FileSysErr),
    #[error(transparent)]
    FoundTooManyCacheElements(FoundTooManyCacheElements),
    #[error(transparent)]
    SendActorMessageErr(SendActorMessageErr),
    #[error(transparent)]
    ReceiveActorMessageErr(ReceiveActorMessageErr),
}

impl From<filesys::FileSysErr> for CacheErr {
    fn from(err: filesys::FileSysErr) -> Self {
        Self::FileSysErr(err)
    }
}

crate::impl_error!(CacheErr {
    CacheElementNotFound,
    CannotOverwriteCacheElement,
    FileSysErr,
    FoundTooManyCacheElements,
    SendActorMessageErr,
    ReceiveActorMessageErr,
});
