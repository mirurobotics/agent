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
mod tests {
    use super::*;
    use crate::test_utils::filesys::abs_path;
    use crate::trace;

    #[test]
    fn from_send_actor_message_err() {
        let err = SendActorMessageErr {
            source: boxed_source(),
            trace: trace!(),
        };
        assert!(matches!(
            ScanErr::from(err),
            ScanErr::SendActorMessageErr(_)
        ));
    }

    #[test]
    fn from_receive_actor_message_err() {
        let err = ReceiveActorMessageErr {
            source: boxed_source(),
            trace: trace!(),
        };
        assert!(matches!(
            ScanErr::from(err),
            ScanErr::ReceiveActorMessageErr(_)
        ));
    }

    #[test]
    fn from_filesys_err() {
        let err = crate::filesys::FileSysErr::PathDoesNotExistErr(
            crate::filesys::errors::PathDoesNotExistErr {
                path: abs_path("nope"),
                trace: trace!(),
            },
        );
        assert!(matches!(ScanErr::from(err), ScanErr::FileSysErr(_)));
    }

    #[test]
    fn from_cache_err() {
        let err = crate::cache::CacheErr::CacheElementNotFound(
            crate::cache::errors::CacheElementNotFound {
                msg: "missing".to_string(),
                trace: trace!(),
            },
        );
        assert!(matches!(ScanErr::from(err), ScanErr::CacheErr(_)));
    }

    fn boxed_source() -> Box<dyn std::error::Error + Send + Sync> {
        Box::new(std::io::Error::other("boom"))
    }
}
