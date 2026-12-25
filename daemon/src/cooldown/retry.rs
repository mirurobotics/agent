// standard crates
use std::fmt::Display;
use std::future::Future;
use std::time::Duration;

// external crates
use tracing::debug;

/// `delay` gets the retry number, 0 for the first retry, and returns `None` to stop.
pub async fn retry<T, E, F, Fut, S, SFut>(
    delay: impl Fn(u32) -> Option<Duration>,
    should_retry: impl Fn(&E) -> bool,
    sleep: S,
    mut operation: F,
) -> Result<T, E>
where
    E: Display,
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, E>>,
    S: Fn(Duration) -> SFut,
    SFut: Future<Output = ()>,
{
    let mut retries: u32 = 0;
    loop {
        match operation().await {
            Err(err) if should_retry(&err) => {
                let Some(wait) = delay(retries) else {
                    return Err(err);
                };
                debug!("operation failed, retrying in {wait:?}: {err}");
                sleep(wait).await;
                retries = retries.saturating_add(1);
            }
            result => return result,
        }
    }
}

#[cfg(test)]
#[path = "retry_tests.rs"]
mod tests;
