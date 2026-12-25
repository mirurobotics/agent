//! Process-wide shutdown types and helpers.
//!
//! [`Latch`] is the process-wide stop latch: one `trigger()` completes every
//! current and future `wait()` that `app::launch` awaits (activation, upgrade
//! reconcile, and the long-running agent). [`RunOutcome`] is how that body
//! or a provisioning command finished; `startup` and the Windows SCM map it to an exit code.

// standard crates
use std::future::Future;

// external crates
use tokio::sync::watch;
use tracing::error;

/// How the agent body or a provisioning command finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    /// It returned normally (including a requested shutdown).
    Completed,
    /// It bailed out early or returned an error.
    Failed,
}

/// One-shot, multi-waiter latch that any thread may trigger, with or without a tokio runtime.
#[derive(Debug, Clone)]
pub struct Latch {
    tx: watch::Sender<bool>,
}

impl Default for Latch {
    fn default() -> Self {
        Self::new()
    }
}

impl Latch {
    /// Creates an untriggered latch.
    pub fn new() -> Self {
        let (tx, _rx) = watch::channel(false);
        Self { tx }
    }

    /// Safe to call repeatedly and from a non-tokio thread.
    pub fn trigger(&self) {
        self.tx.send_replace(true);
    }

    /// Whether [`trigger`](Self::trigger) has been called.
    pub fn is_triggered(&self) -> bool {
        *self.tx.borrow()
    }

    /// Resolves once triggered, even before this call, or once every `Latch` handle is dropped.
    pub fn wait(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut rx = self.tx.subscribe();
        async move {
            let _ = rx.wait_for(|triggered| *triggered).await;
        }
    }
}

pub(crate) fn record_shutdown<T, E>(first_err: &mut Option<T>, target: &str, result: Result<(), E>)
where
    E: std::fmt::Display + Into<T>,
{
    if let Err(err) = result {
        error!("failed to shutdown {target}: {err}");
        first_err.get_or_insert(err.into());
    }
}
