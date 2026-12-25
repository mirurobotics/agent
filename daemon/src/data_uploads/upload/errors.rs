// internal crates
use crate::errors::Trace;
pub use crate::queue::{EnqueueErr, QueueFullErr};

pub type SendActorMessageErr = crate::cache::errors::SendActorMessageErr;
pub type ReceiveActorMessageErr = crate::cache::errors::ReceiveActorMessageErr;

#[derive(Debug, thiserror::Error)]
#[error("upload executor error: {source}")]
pub struct ExecutorErr {
    #[source]
    pub source: Box<dyn std::error::Error + Send + Sync>,
    pub is_terminal: bool,
    pub is_network_conn_err: bool,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for ExecutorErr {
    fn is_terminal(&self) -> bool {
        self.is_terminal
    }
    fn is_network_conn_err(&self) -> bool {
        self.is_network_conn_err
    }
}

/// The transfer layer's own preconditions, carried as the `source` of an [`ExecutorErr`].
#[derive(Debug, thiserror::Error)]
pub enum TransferErr {
    #[error("unrecognized upload credential scheme")]
    UnrecognizedScheme,
    #[error("s3 scheme is missing s3_credentials")]
    MissingS3Credentials,
    #[error("gcs scheme is missing gcs_credentials")]
    MissingGcsCredentials,
    #[error("gcs access token is empty or not a valid header value")]
    InvalidGcsToken,
}

impl crate::errors::Error for TransferErr {}

#[derive(Debug, thiserror::Error)]
pub enum UploadErr {
    #[error(transparent)]
    EnqueueErr(#[from] EnqueueErr),
    #[error(transparent)]
    ExecutorErr(ExecutorErr),
    #[error(transparent)]
    SendActorMessageErr(SendActorMessageErr),
    #[error(transparent)]
    ReceiveActorMessageErr(ReceiveActorMessageErr),
}

crate::impl_error!(UploadErr {
    EnqueueErr,
    ExecutorErr,
    SendActorMessageErr,
    ReceiveActorMessageErr
});

pub(crate) fn executor_err<E>(source: E) -> UploadErr
where
    E: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    wrap_executor_err(source, false, false)
}

pub(crate) fn classified_executor_err<E>(source: E) -> UploadErr
where
    E: crate::errors::Error + Send + Sync + 'static,
{
    let is_terminal = source.is_terminal();
    let is_network_conn_err = source.is_network_conn_err();
    wrap_executor_err(source, is_terminal, is_network_conn_err)
}

fn wrap_executor_err<E>(source: E, is_terminal: bool, is_network_conn_err: bool) -> UploadErr
where
    E: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    UploadErr::ExecutorErr(ExecutorErr {
        source: source.into(),
        is_terminal,
        is_network_conn_err,
        trace: crate::trace!(),
    })
}

#[cfg(test)]
#[path = "errors_tests.rs"]
mod tests;
