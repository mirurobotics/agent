// standard crates
use std::future::Future;
use std::sync::Arc;

// internal crates
use crate::calibrations::{
    errors::{CalibrationTooLargeErr, CalibrationsErr},
    invalidation::Invalidation,
    job::Job,
    queue::{Queue, QueueEntry, QueueSnapshotFile},
    report::{self, Report},
    sender::Sender,
};
use crate::errors::Error;
use crate::filesys::{dirs, files, Dir, File, WriteOptions};
use crate::queue::{self, Persistence, QueueJob, RetryPolicy, Verdict};
use crate::trace;

// external crates
use chrono::{DateTime, TimeDelta, Utc};
use tracing::{debug, error, info, warn};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct UploaderOptions {
    /// The most reports and invalidations queued at once; intake is rejected beyond it.
    pub capacity: usize,
    /// The largest report data accepted, in bytes.
    pub max_report_bytes: u64,
    /// A job's age counts from when it was queued.
    pub retry: RetryPolicy,
}

// A calibration is costly to redo, so it is retried far longer than a data upload is.
impl Default for UploaderOptions {
    fn default() -> Self {
        Self {
            capacity: 1000,
            max_report_bytes: 1024 * 1024,
            retry: RetryPolicy {
                max_age: TimeDelta::days(90),
                ..RetryPolicy::default()
            },
        }
    }
}

pub(crate) type NextAttempt = queue::NextAttempt<Job>;

/// Single-threaded state and logic that `Uploader` runs inside an actor.
pub struct UploaderImpl<S, N> {
    sender: Arc<S>,
    queue: Queue,
    persisted: bool,
    reports: Dir,
    options: UploaderOptions,
    now_fn: N,
}

impl<S, N> UploaderImpl<S, N>
where
    S: Sender + 'static,
    N: Fn() -> DateTime<Utc> + Send + Sync + 'static,
{
    pub(crate) fn new(
        sender: Arc<S>,
        snapshot_file: Option<QueueSnapshotFile>,
        reports: Dir,
        options: UploaderOptions,
        now_fn: N,
    ) -> Self {
        let persisted = snapshot_file.is_some();
        let queue = match snapshot_file {
            Some(file) => Queue::from_snapshot(options.capacity, file, Persistence::Durable),
            None => Queue::new(options.capacity),
        };
        Self {
            sender,
            queue,
            persisted,
            reports,
            options,
            now_fn,
        }
    }

    // The queue file an in-memory queue couldn't open may still name these files.
    pub(crate) async fn prune_orphans(&self) {
        if !self.persisted {
            return;
        }
        let queued = self
            .queue
            .iter()
            .map(|entry| report::report_file_name(entry.id));
        dirs::delete_files_except(&self.reports, &queued.collect()).await;
    }

    // The entry goes first, so a crash leaves an entry that `attempt` fails for good.
    pub(crate) async fn enqueue_report(
        &mut self,
        report: &Report,
    ) -> Result<Uuid, CalibrationsErr> {
        let bytes = report.data.as_bytes();
        self.verify_size(bytes.len() as u64)?;
        let job = Job::Report(report.metadata.clone());
        let id = self.queue.enqueue(job).await?;
        let file = self.report_file(id);
        if let Err(err) = files::write_bytes(&file, bytes, WriteOptions::OVERWRITE_ATOMIC).await {
            self.queue.ack(id).await;
            return Err(err.into());
        }
        Ok(id)
    }

    pub(crate) async fn enqueue_invalidation(
        &mut self,
        invalidation: Invalidation,
    ) -> Result<Uuid, CalibrationsErr> {
        let job = Job::Invalidation(invalidation);
        Ok(self.queue.enqueue(job).await?)
    }

    pub(crate) fn len(&self) -> usize {
        self.queue.len()
    }

    pub(crate) async fn next_attempt(&mut self) -> NextAttempt {
        let now = (self.now_fn)();
        let horizon = self.options.retry.horizon(now);
        self.queue.next_attempt(now, horizon).await
    }

    pub(crate) fn attempt(
        &self,
        entry: &QueueEntry,
    ) -> impl Future<Output = Result<(), CalibrationsErr>> {
        let sender = self.sender.clone();
        let file = self.report_file(entry.id);
        let job = entry.job.clone();
        async move {
            match job {
                Job::Report(metadata) => {
                    let data = report::read_data(&file).await?;
                    sender.send(Report { metadata, data }).await
                }
                Job::Invalidation(invalidation) => sender.invalidate(invalidation).await,
            }
        }
    }

    pub(crate) async fn finish_attempt(
        &mut self,
        entry: QueueEntry,
        result: Result<(), CalibrationsErr>,
    ) {
        match result {
            Ok(()) => {
                Self::log_success(&entry);
                self.remove(entry.id).await;
            }
            Err(err) => self.handle_failure(entry, err).await,
        }
    }

    async fn handle_failure(&mut self, mut entry: QueueEntry, err: CalibrationsErr) {
        let age = (self.now_fn)() - entry.job.queued_at();
        match self.options.retry.on_failure(&err, entry.attempts, age) {
            Verdict::Retry {
                attempts,
                wait_secs,
            } => {
                entry.attempts = attempts;
                Self::log_failure(&entry, &err);
                self.retry_after(entry.id, attempts, wait_secs).await;
            }
            Verdict::Terminal { .. } => {
                Self::log_terminal_drop(&entry, &err);
                self.remove(entry.id).await;
            }
            Verdict::OutOfAttempts { attempts } => {
                entry.attempts = attempts;
                Self::log_dropped(&entry, &err);
                self.remove(entry.id).await;
            }
            Verdict::TooOld { age, .. } => {
                Self::log_age_drop(&entry, age, &err);
                self.remove(entry.id).await;
            }
        }
    }

    async fn retry_after(&mut self, id: Uuid, attempts: u32, wait_secs: i64) {
        let next_attempt_at = (self.now_fn)() + TimeDelta::seconds(wait_secs.max(0));
        self.queue.retry(id, attempts, next_attempt_at).await;
    }

    // The entry goes first, so a crash leaves a file that `prune_orphans` deletes.
    pub(crate) async fn remove(&mut self, id: Uuid) {
        self.queue.ack(id).await;
        files::delete_or_warn(&self.report_file(id)).await;
    }

    fn verify_size(&self, report_bytes: u64) -> Result<(), CalibrationTooLargeErr> {
        if report_bytes <= self.options.max_report_bytes {
            return Ok(());
        }
        let err = CalibrationTooLargeErr {
            report_bytes,
            max_bytes: self.options.max_report_bytes,
            trace: trace!(),
        };
        warn!("calibrations: rejecting report: {err}");
        Err(err)
    }

    fn report_file(&self, id: Uuid) -> File {
        report::report_file(&self.reports, id)
    }

    fn log_failure(entry: &QueueEntry, err: &CalibrationsErr) {
        if err.is_network_conn_err() {
            Self::log_network_conn_err(entry, err);
        } else {
            Self::log_counted_failure(entry, err);
        }
    }

    fn log_network_conn_err(entry: &QueueEntry, err: &CalibrationsErr) {
        let (id, name) = (entry.id, entry.job.name());
        debug!("calibrations: failed to reach the control plane with {name} ({id}): {err}");
    }

    fn log_counted_failure(entry: &QueueEntry, err: &CalibrationsErr) {
        let (id, name, attempts) = (entry.id, entry.job.name(), entry.attempts);
        warn!("calibrations: attempt {attempts} to upload {name} ({id}) failed; will retry: {err}");
    }

    fn log_success(entry: &QueueEntry) {
        let (id, name) = (entry.id, entry.job.name());
        info!("calibrations: uploaded {name} ({id})");
    }

    fn log_dropped(entry: &QueueEntry, err: &CalibrationsErr) {
        let (id, name, attempts) = (entry.id, entry.job.name(), entry.attempts);
        error!("calibrations: dropping {name} ({id}) after {attempts} attempts: {err}");
    }

    fn log_age_drop(entry: &QueueEntry, age: TimeDelta, err: &CalibrationsErr) {
        let (id, name, days) = (entry.id, entry.job.name(), age.num_days());
        error!("calibrations: dropping {name} ({id}), still unsent after {days} days: {err}");
    }

    fn log_terminal_drop(entry: &QueueEntry, err: &CalibrationsErr) {
        let (id, name) = (entry.id, entry.job.name());
        error!("calibrations: dropping {name} ({id}), which can never be uploaded: {err}");
    }
}

#[cfg(test)]
#[path = "uploader_impl_tests.rs"]
mod tests;
