// internal crates
use crate::errors::Trace;
use crate::models::FileRuleID;

// reuse the actor-channel errors exactly as sync/errors.rs does
pub type SendActorMessageErr = crate::cache::errors::SendActorMessageErr;
pub type ReceiveActorMessageErr = crate::cache::errors::ReceiveActorMessageErr;

#[derive(Debug, thiserror::Error)]
#[error("duplicate file rule id in rule set: '{file_rule_id}'")]
pub struct DuplicateFileRuleID {
    pub file_rule_id: FileRuleID,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for DuplicateFileRuleID {}

#[derive(Debug, thiserror::Error)]
#[error("internal scan error: {message}")]
pub struct InternalError {
    pub message: String,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for InternalError {}

#[derive(Debug, thiserror::Error)]
pub enum ScanErr {
    #[error(transparent)]
    SendActorMessageErr(SendActorMessageErr),
    #[error(transparent)]
    ReceiveActorMessageErr(ReceiveActorMessageErr),
    #[error(transparent)]
    DuplicateFileRuleID(DuplicateFileRuleID),
    #[error(transparent)]
    InternalError(InternalError),
    #[error(transparent)]
    FileSysErr(crate::filesys::FileSysErr),
    #[error(transparent)]
    CacheErr(crate::cache::CacheErr),
}

impl From<SendActorMessageErr> for ScanErr {
    fn from(err: SendActorMessageErr) -> Self {
        Self::SendActorMessageErr(err)
    }
}

impl From<ReceiveActorMessageErr> for ScanErr {
    fn from(err: ReceiveActorMessageErr) -> Self {
        Self::ReceiveActorMessageErr(err)
    }
}

impl From<crate::filesys::FileSysErr> for ScanErr {
    fn from(err: crate::filesys::FileSysErr) -> Self {
        Self::FileSysErr(err)
    }
}

impl From<crate::cache::CacheErr> for ScanErr {
    fn from(err: crate::cache::CacheErr) -> Self {
        Self::CacheErr(err)
    }
}

crate::impl_error!(ScanErr {
    SendActorMessageErr,
    ReceiveActorMessageErr,
    DuplicateFileRuleID,
    InternalError,
    FileSysErr,
    CacheErr,
});

#[cfg(test)]
#[path = "errors_tests.rs"]
mod tests;
