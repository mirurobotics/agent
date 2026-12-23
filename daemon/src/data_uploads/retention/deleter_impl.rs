// standard crates
use std::fs::Metadata;
use std::sync::Arc;
use std::time::SystemTime;

// internal crates
use crate::cooldown;
use crate::data_uploads::retention::{
    errors::*,
    job::Job,
    queue::{DeleteQueueSnapshotFile, Queue, QueueEntry},
};
use crate::filesys::{errors::FileSysErr, files};
use crate::queue::Persistence;

// external crates
use chrono::{DateTime, TimeDelta, Utc};
use tracing::{error, info, warn};

const DEFAULT_QUEUE_CAPACITY: usize = 4096;
const DEFAULT_ATTEMPTS: u32 = 10;

pub struct DeleterArgs {
    pub now_fn: Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>,
    pub queue_capacity: usize,
    pub snapshot_file: Option<DeleteQueueSnapshotFile>,
    pub attempts: u32,
    pub backoff: cooldown::Backoff,
}

impl Default for DeleterArgs {
    fn default() -> Self {
        Self {
            now_fn: Arc::new(Utc::now),
            queue_capacity: DEFAULT_QUEUE_CAPACITY,
            snapshot_file: None,
            attempts: DEFAULT_ATTEMPTS,
            backoff: cooldown::Backoff {
                base_secs: 10,
                growth_factor: 2,
                max_secs: 3600,
            },
        }
    }
}

pub struct DeleterImpl {
    queue: Queue,
    now_fn: Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>,
    attempts: u32,
    backoff: cooldown::Backoff,
}

enum SweepOutcome {
    Failed,
    Deleted,
    AlreadyGone,
    Changed,
}

impl DeleterImpl {
    pub fn new(args: DeleterArgs) -> Self {
        let queue = match args.snapshot_file {
            Some(snapshot_file) => {
                Queue::from_snapshot(args.queue_capacity, snapshot_file, Persistence::BestEffort)
            }
            None => Queue::new(args.queue_capacity),
        };
        Self {
            queue,
            now_fn: args.now_fn,
            attempts: args.attempts,
            backoff: args.backoff,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.queue.len()
    }

    pub(crate) async fn enqueue(&mut self, job: Job) -> Result<(), DeleteErr> {
        self.queue.enqueue(job).await?;
        Ok(())
    }

    pub(crate) async fn sweep(&mut self) -> Result<(), DeleteErr> {
        let now = (self.now_fn)();
        for _ in 0..self.queue.count_ready(now) {
            let Some(entry) = self.queue.next_ready(now) else {
                break;
            };
            match Self::sweep_entry(&entry.job).await {
                SweepOutcome::Failed => self.handle_counted_failure(entry, now).await,
                SweepOutcome::Deleted | SweepOutcome::AlreadyGone | SweepOutcome::Changed => {
                    self.queue.ack(entry.id).await;
                }
            }
        }
        Ok(())
    }

    async fn handle_counted_failure(&mut self, mut entry: QueueEntry, now: DateTime<Utc>) {
        entry.attempts += 1;
        if entry.attempts >= self.attempts {
            Self::log_exhausted_drop(&entry);
            self.queue.ack(entry.id).await;
            return;
        }

        let wait = cooldown::calc(&self.backoff, entry.attempts - 1).max(0);
        warn!(
            "delete: attempt {} of {} failed for {}; retrying in {wait}s",
            entry.attempts, self.attempts, entry.job.file
        );
        let next_attempt_at = now + TimeDelta::seconds(wait);
        self.queue
            .retry(entry.id, entry.attempts, next_attempt_at)
            .await;
    }

    async fn sweep_entry(entry: &Job) -> SweepOutcome {
        let metadata = match Self::stat_file(entry).await {
            Ok(metadata) => metadata,
            Err(outcome) => return outcome,
        };
        if let Some(outcome) = Self::check_file_identity(entry, &metadata).await {
            return outcome;
        }
        Self::delete_file(entry).await
    }

    async fn stat_file(entry: &Job) -> Result<Metadata, SweepOutcome> {
        match files::metadata(&entry.file).await {
            Ok(metadata) => Ok(metadata),
            Err(FileSysErr::PathDoesNotExistErr(_)) => {
                info!("delete: {} already gone; dropping entry", entry.file);
                Err(SweepOutcome::AlreadyGone)
            }
            Err(err) => {
                warn!("delete: failed to stat {}: {err:?}", entry.file);
                Err(SweepOutcome::Failed)
            }
        }
    }

    async fn check_file_identity(entry: &Job, metadata: &Metadata) -> Option<SweepOutcome> {
        if metadata.len() != entry.size {
            info!(
                "delete: {} changed since upload; dropping without deleting",
                entry.file
            );
            return Some(SweepOutcome::Changed);
        }
        let mtime = DateTime::<Utc>::from(metadata.modified().unwrap_or(SystemTime::now()));
        if mtime == entry.mtime {
            return None;
        }
        Self::check_digest_mismatch(entry).await
    }

    async fn check_digest_mismatch(entry: &Job) -> Option<SweepOutcome> {
        match files::sha256(&entry.file).await {
            Ok(digest) if digest == entry.digest => None,
            Ok(_) => {
                info!(
                    "delete: {} changed since upload; dropping without deleting",
                    entry.file
                );
                Some(SweepOutcome::Changed)
            }
            Err(FileSysErr::PathDoesNotExistErr(_)) => {
                info!("delete: {} already gone; dropping entry", entry.file);
                Some(SweepOutcome::AlreadyGone)
            }
            Err(err) => {
                warn!("delete: failed to hash {}: {err:?}", entry.file);
                Some(SweepOutcome::Failed)
            }
        }
    }

    async fn delete_file(entry: &Job) -> SweepOutcome {
        match files::delete(&entry.file).await {
            Ok(()) => {
                info!(
                    "delete: deleted {} (rule {}, deployment {})",
                    entry.file, entry.file_rule_id, entry.deployment_id
                );
                SweepOutcome::Deleted
            }
            Err(err) => {
                warn!("delete: failed to delete {}: {err:?}", entry.file);
                SweepOutcome::Failed
            }
        }
    }

    fn log_exhausted_drop(entry: &QueueEntry) {
        error!(
            "delete: giving up on {} after {} attempts (rule {}, deployment {}, \
             digest {}); the file is left on disk and the agent will not retry it",
            entry.job.file,
            entry.attempts,
            entry.job.file_rule_id,
            entry.job.deployment_id,
            entry.job.digest
        );
    }
}

#[cfg(test)]
#[path = "deleter_impl_tests.rs"]
mod tests;
