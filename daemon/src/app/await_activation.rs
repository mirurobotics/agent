// standard crates
use std::future::Future;
use std::time::Duration;

// internal crates
use crate::disk::{self, Layout};

// external crates
use tokio::pin;
use tracing::info;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Activated,
    ShutdownRequested,
}

pub async fn await_activation<F, Fut, S>(layout: &Layout, sleep_fn: F, shutdown: S) -> Outcome
where
    F: Fn(Duration) -> Fut,
    Fut: Future<Output = ()> + Send,
    S: Future<Output = ()> + Send,
{
    if disk::assert_activated(layout).is_ok() {
        info!("Device activated; starting daemon.");
        return Outcome::Activated;
    }

    info!("Device is not yet activated; waiting for provisioning...");

    pin!(shutdown);
    let mut cycle: u64 = 1;

    loop {
        tokio::select! {
            biased;
            _ = &mut shutdown => {
                info!("Shutdown received while waiting for activation");
                return Outcome::ShutdownRequested;
            }
            _ = sleep_fn(Duration::from_secs(1)) => {
                if disk::assert_activated(layout).is_ok() {
                    info!("Device activated; starting daemon.");
                    return Outcome::Activated;
                }
                if should_log(cycle) {
                    info!("Still waiting for activation (waited {cycle}s)...");
                }
                cycle = cycle.saturating_add(1);
            }
        }
    }
}

pub fn should_log(cycle: u64) -> bool {
    if cycle < 2 {
        return false;
    }
    if cycle <= 1024 {
        return cycle.is_power_of_two();
    }
    cycle.is_multiple_of(1024)
}

#[cfg(test)]
#[path = "await_activation_tests.rs"]
mod tests;
