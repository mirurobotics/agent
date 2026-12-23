// internal crates
use crate::sync::errors::*;
use crate::trace;

// external crates
use futures::stream::{self, StreamExt};

// Bounds in-flight backend requests per sync phase on a constrained device.
const MAX_CONCURRENT_REQUESTS: usize = 4;

pub(super) async fn run_bounded<T, F, Fut>(items: Vec<T>, operation: F) -> Result<(), SyncErr>
where
    F: FnMut(T) -> Fut,
    Fut: std::future::Future<Output = Result<(), SyncErr>>,
{
    let errors: Vec<SyncErr> = stream::iter(items)
        .map(operation)
        .buffer_unordered(MAX_CONCURRENT_REQUESTS)
        .filter_map(|result| async move { result.err() })
        .collect()
        .await;

    if errors.is_empty() {
        Ok(())
    } else {
        Err(SyncErr::SyncErrors(SyncErrors {
            errors,
            trace: trace!(),
        }))
    }
}
