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
    /// The most reports and invalidations queued at once; intake is rejected
    /// beyond it.
    pub capacity: usize,
    /// The largest report data accepted, in bytes.
    pub max_report_bytes: u64,
    /// When a failed job is retried and when it is dropped. Its age counts
    /// from when it was queued.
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

/// Single-threaded calibration uploader state and logic: the queue of report
/// metadata, the directory of report files, and the sender that uploads them.
/// [`Uploader`] runs it inside an actor and does the waiting.
///
/// Each queued report's data is its own file, `<reports>/<entry id>`, so large
/// data is never rewritten with the queue. A failed report is
/// retried at the tail of the queue after its own backoff, as in
/// `data_uploads::upload`, so one failing report never blocks the others.
///
/// [`Uploader`]: crate::calibrations::Uploader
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
mod tests {
    // standard crates
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    // internal crates
    use super::{NextAttempt, QueueEntry, UploaderImpl, UploaderOptions};
    use crate::test_utils::calibration_sender::{MockCalibrationSender, Step};
    use crate::test_utils::calibrations::{layout, received_at, report, report_id};
    use crate::test_utils::filesys::dirs as test_dirs;
    use miru_daemon::calibrations::{CalibrationsErr, Invalidation, Job, Queue, QueueSnapshotFile};
    use miru_daemon::disk::layout::CalibrationsLayout;
    use miru_daemon::filesys::{dirs, files, File, PathExt, WriteOptions};
    use miru_daemon::queue::{Persistence, RetryPolicy};

    // external crates
    use chrono::{DateTime, TimeDelta, Utc};
    use uuid::Uuid;

    type Clock = Box<dyn Fn() -> DateTime<Utc> + Send + Sync>;
    type TestUploader = UploaderImpl<MockCalibrationSender, Clock>;

    struct Fixture {
        _dir: test_dirs::TempDir,
        layout: CalibrationsLayout,
        sender: Arc<MockCalibrationSender>,
        clock: Arc<Mutex<DateTime<Utc>>>,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = test_dirs::temp("calibration_uploader_test").unwrap();
            let layout = layout(&dir);
            let (sender, _) = MockCalibrationSender::new();
            Self {
                _dir: dir,
                layout,
                sender,
                clock: Arc::new(Mutex::new(received_at())),
            }
        }

        async fn snapshot_file(&self) -> QueueSnapshotFile {
            QueueSnapshotFile::new_with_default(self.layout.queue(), Default::default())
                .await
                .unwrap()
        }

        async fn queued_on_disk(&self) -> Vec<QueueEntry> {
            let snapshot_file = self.snapshot_file().await;
            let queue = Queue::from_snapshot(1000, snapshot_file, Persistence::Durable);
            queue.iter().cloned().collect()
        }

        async fn uploader(&self) -> TestUploader {
            self.uploader_with(UploaderOptions::default()).await
        }

        async fn uploader_with(&self, options: UploaderOptions) -> TestUploader {
            let snapshot_file = Some(self.snapshot_file().await);
            self.uploader_on(snapshot_file, options)
        }

        fn uploader_on(
            &self,
            snapshot_file: Option<QueueSnapshotFile>,
            options: UploaderOptions,
        ) -> TestUploader {
            let clock = self.clock.clone();
            let now_fn: Clock = Box::new(move || *clock.lock().unwrap());
            UploaderImpl::new(
                self.sender.clone(),
                snapshot_file,
                self.layout.reports(),
                options,
                now_fn,
            )
        }

        fn advance(&self, delta: TimeDelta) {
            *self.clock.lock().unwrap() += delta;
        }

        fn advance_secs(&self, secs: u64) {
            self.advance(TimeDelta::seconds(secs as i64));
        }

        fn report_file(&self, id: Uuid) -> File {
            self.layout.reports().file(&id.to_string())
        }

        fn sent(&self) -> Vec<String> {
            self.sender.sent()
        }
    }

    async fn preloaded(fixture: &Fixture, slugs: &[&str]) -> Vec<Uuid> {
        let mut queue =
            Queue::from_snapshot(1000, fixture.snapshot_file().await, Persistence::Durable);
        let mut ids = Vec::with_capacity(slugs.len());
        for slug in slugs {
            let report = report(slug);
            let id = queue.enqueue(Job::Report(report.metadata)).await.unwrap();
            files::write_string(
                &fixture.report_file(id),
                &report.data,
                WriteOptions::OVERWRITE_ATOMIC,
            )
            .await
            .unwrap();
            ids.push(id);
        }
        ids
    }

    async fn run_next_attempt(uploader: &mut TestUploader) {
        let next = uploader.next_attempt().await;
        let NextAttempt::Ready(entry) = next else {
            panic!("no report is due: {next:?}");
        };
        let result = uploader.attempt(&entry).await;
        uploader.finish_attempt(entry, result).await;
    }

    async fn assert_backoff(uploader: &mut TestUploader, secs: u64) {
        let wait = Duration::from_secs(secs);
        assert_eq!(uploader.next_attempt().await, NextAttempt::Backoff(wait));
    }

    async fn assert_empty(uploader: &mut TestUploader) {
        assert_eq!(uploader.next_attempt().await, NextAttempt::Empty);
    }

    fn strings(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    fn invalidation_at(invalidated_at: DateTime<Utc>) -> Invalidation {
        Invalidation {
            report_id: report_id("a"),
            invalidated_at,
            reason: "power cycle".to_string(),
        }
    }

    // =============================== OPTIONS ================================ //
    #[test]
    fn default_options_are_1000_reports_of_1_mib() {
        let options = UploaderOptions::default();
        assert_eq!(options.capacity, 1000);
        assert_eq!(options.max_report_bytes, 1024 * 1024);
    }

    // ================================= NEW ================================== //
    #[tokio::test]
    async fn without_a_queue_file_the_queue_lives_in_memory() {
        let fixture = Fixture::new();
        let mut uploader = fixture.uploader_on(None, UploaderOptions::default());

        uploader.enqueue_report(&report("a")).await.unwrap();

        assert_eq!(uploader.len(), 1);
        assert!(!fixture.layout.queue().exists());
    }

    // ============================ PRUNE ORPHANS ============================= //
    #[tokio::test]
    async fn an_in_memory_queue_prunes_no_report_files() {
        let fixture = Fixture::new();
        let ids = preloaded(&fixture, &["a"]).await;
        let uploader = fixture.uploader_on(None, UploaderOptions::default());

        uploader.prune_orphans().await;

        assert!(fixture.report_file(ids[0]).exists());
    }

    #[tokio::test]
    async fn a_missing_reports_directory_is_not_created() {
        let fixture = Fixture::new();
        let uploader = fixture.uploader().await;

        uploader.prune_orphans().await;

        assert!(!fixture.layout.reports().exists());
    }

    #[tokio::test]
    async fn an_unlistable_reports_directory_is_left_alone() {
        let fixture = Fixture::new();
        // a regular file where the reports directory should be
        let blocker = File::new(fixture.layout.reports().path().clone());
        files::write_string(&blocker, "x", WriteOptions::OVERWRITE_ATOMIC)
            .await
            .unwrap();
        let uploader = fixture.uploader().await;

        uploader.prune_orphans().await;

        assert!(blocker.exists());
    }

    #[tokio::test]
    async fn report_files_with_no_queue_entry_are_pruned() {
        let fixture = Fixture::new();
        let ids = preloaded(&fixture, &["a"]).await;
        let stray = fixture.report_file(Uuid::new_v4());
        let other = fixture.layout.reports().file("notes.txt");
        for file in [&stray, &other] {
            files::write_string(file, "{}", WriteOptions::OVERWRITE_ATOMIC)
                .await
                .unwrap();
        }
        let uploader = fixture.uploader().await;

        uploader.prune_orphans().await;

        let left = dirs::files(&fixture.layout.reports()).await.unwrap();
        assert_eq!(left, vec![fixture.report_file(ids[0])]);
    }

    // =============================== ENQUEUE ================================ //
    #[tokio::test]
    async fn stores_metadata_in_queue_and_data_in_report_file() {
        let fixture = Fixture::new();
        let mut uploader = fixture.uploader().await;

        let id = uploader.enqueue_report(&report("a")).await.unwrap();

        let entry = QueueEntry {
            id,
            job: Job::Report(report("a").metadata),
            attempts: 0,
            next_attempt_at: None,
        };
        assert_eq!(fixture.queued_on_disk().await, [entry]);
        let data = files::read_string(&fixture.report_file(id)).await.unwrap();
        assert_eq!(data, report("a").data);
    }

    #[tokio::test]
    async fn queues_an_invalidation_without_a_report_file() {
        let fixture = Fixture::new();
        let mut uploader = fixture.uploader().await;
        let invalidation = invalidation_at(received_at());

        let id = uploader
            .enqueue_invalidation(invalidation.clone())
            .await
            .unwrap();

        let job = Job::Invalidation(invalidation);
        let entry = QueueEntry {
            id,
            job,
            attempts: 0,
            next_attempt_at: None,
        };
        assert_eq!(fixture.queued_on_disk().await, [entry]);
        assert!(!fixture.report_file(id).exists());
    }

    #[tokio::test]
    async fn an_oversized_report_is_rejected_and_writes_nothing() {
        let fixture = Fixture::new();
        let options = UploaderOptions {
            max_report_bytes: 100,
            ..UploaderOptions::default()
        };
        let mut uploader = fixture.uploader_with(options).await;
        let mut big = report("arm");
        big.data = "x".repeat(200);

        let err = uploader.enqueue_report(&big).await.unwrap_err();

        assert!(matches!(err, CalibrationsErr::TooLargeErr(_)), "{err:?}");
        assert_eq!(uploader.len(), 0);
        assert!(!fixture.layout.reports().exists());
    }

    #[tokio::test]
    async fn a_full_queue_rejects_a_report_keeping_what_it_has() {
        let fixture = Fixture::new();
        let options = UploaderOptions {
            capacity: 1,
            ..UploaderOptions::default()
        };
        let mut uploader = fixture.uploader_with(options).await;
        uploader.enqueue_report(&report("a")).await.unwrap();

        let err = uploader.enqueue_report(&report("b")).await.unwrap_err();

        assert!(matches!(err, CalibrationsErr::QueueFullErr(_)), "{err:?}");
        assert_eq!(uploader.len(), 1);
    }

    #[tokio::test]
    async fn a_queue_write_failure_queues_nothing() {
        let fixture = Fixture::new();
        let mut uploader = fixture.uploader().await;
        // a non-empty directory where the queue file should be can't be replaced
        files::delete(&fixture.layout.queue()).await.unwrap();
        let blocker = fixture.layout.root.subdir("queue.json");
        files::write_string(&blocker.file("x"), "x", WriteOptions::OVERWRITE_ATOMIC)
            .await
            .unwrap();

        let err = uploader.enqueue_report(&report("a")).await.unwrap_err();

        assert!(matches!(err, CalibrationsErr::FileSysErr(_)), "{err:?}");
        assert_eq!(uploader.len(), 0);
        assert!(!fixture.layout.reports().exists());
    }

    #[tokio::test]
    async fn a_report_file_write_failure_queues_nothing() {
        let fixture = Fixture::new();
        // a regular file where the reports directory should be
        let blocker = File::new(fixture.layout.reports().path().clone());
        files::write_string(&blocker, "x", WriteOptions::OVERWRITE_ATOMIC)
            .await
            .unwrap();
        let mut uploader = fixture.uploader().await;

        let err = uploader.enqueue_report(&report("a")).await.unwrap_err();

        assert!(matches!(err, CalibrationsErr::FileSysErr(_)), "{err:?}");
        assert_eq!(uploader.len(), 0);
    }

    // ============================= NEXT ATTEMPT ============================= //
    #[tokio::test]
    async fn a_deadline_past_the_longest_backoff_is_pulled_in() {
        let fixture = Fixture::new();
        let ids = preloaded(&fixture, &["a"]).await;
        // a deadline a clock jump left far beyond the 1 h cap
        let mut queue =
            Queue::from_snapshot(1000, fixture.snapshot_file().await, Persistence::Durable);
        let far = received_at() + TimeDelta::days(30);
        assert!(queue.retry(ids[0], 1, far).await);
        let mut uploader = fixture.uploader().await;

        assert_backoff(&mut uploader, 3600).await;
    }

    // =============================== ATTEMPT ================================ //
    #[tokio::test]
    async fn every_attempt_sends_the_reports_own_report_id() {
        let fixture = Fixture::new();
        fixture.sender.push(Step::Server);
        let mut uploader = fixture.uploader().await;
        let report = report("a");
        let id = report.metadata.report_id;
        uploader.enqueue_report(&report).await.unwrap();

        run_next_attempt(&mut uploader).await;
        fixture.advance_secs(10);
        run_next_attempt(&mut uploader).await;

        assert_eq!(fixture.sender.report_ids(), [id, id]);
    }

    #[tokio::test]
    async fn a_report_whose_file_is_missing_is_dropped() {
        let fixture = Fixture::new();
        let ids = preloaded(&fixture, &["a"]).await;
        files::delete(&fixture.report_file(ids[0])).await.unwrap();
        let mut uploader = fixture.uploader().await;

        run_next_attempt(&mut uploader).await;

        assert!(fixture.sent().is_empty());
        assert_empty(&mut uploader).await;
    }

    #[tokio::test]
    async fn an_unreadable_report_is_dropped_without_sending() {
        let fixture = Fixture::new();
        let ids = preloaded(&fixture, &["a"]).await;
        files::write_bytes(
            &fixture.report_file(ids[0]),
            &[0xff, 0xfe],
            WriteOptions::OVERWRITE_ATOMIC,
        )
        .await
        .unwrap();
        let mut uploader = fixture.uploader().await;

        run_next_attempt(&mut uploader).await;

        assert!(fixture.sent().is_empty());
        assert_empty(&mut uploader).await;
        assert!(!fixture.report_file(ids[0]).exists());
    }

    #[tokio::test]
    async fn a_read_error_is_retried() {
        let fixture = Fixture::new();
        let ids = preloaded(&fixture, &["a"]).await;
        // a directory where the report file should be cannot be read
        files::delete(&fixture.report_file(ids[0])).await.unwrap();
        let dir = fixture.layout.reports().subdir(ids[0].to_string());
        dirs::create(&dir).await.unwrap();
        let mut uploader = fixture.uploader().await;

        run_next_attempt(&mut uploader).await;

        assert!(fixture.sent().is_empty());
        assert_backoff(&mut uploader, 10).await;
    }

    #[tokio::test]
    async fn an_invalidation_is_sent_as_one_and_dequeued() {
        let fixture = Fixture::new();
        let mut uploader = fixture.uploader().await;
        let invalidation = invalidation_at(received_at());
        uploader
            .enqueue_invalidation(invalidation.clone())
            .await
            .unwrap();

        run_next_attempt(&mut uploader).await;

        assert_eq!(fixture.sender.invalidations(), [invalidation]);
        assert!(fixture.sent().is_empty());
        assert_empty(&mut uploader).await;
    }

    #[tokio::test]
    async fn an_invalidation_of_an_unrecorded_report_is_retried() {
        // the second wait doubles, so the 404 counts as an attempt
        let fixture = Fixture::new();
        fixture.sender.push(Step::NotRecorded);
        fixture.sender.push(Step::NotRecorded);
        let mut uploader = fixture.uploader().await;
        uploader
            .enqueue_invalidation(invalidation_at(received_at()))
            .await
            .unwrap();

        run_next_attempt(&mut uploader).await;
        fixture.advance_secs(10);
        run_next_attempt(&mut uploader).await;

        assert_backoff(&mut uploader, 20).await;
    }

    // ============================ FINISH ATTEMPT ============================ //
    #[tokio::test]
    async fn a_sent_report_is_dequeued_and_its_file_deleted() {
        let fixture = Fixture::new();
        let mut uploader = fixture.uploader().await;
        let id = uploader.enqueue_report(&report("a")).await.unwrap();

        run_next_attempt(&mut uploader).await;

        assert!(fixture.queued_on_disk().await.is_empty());
        assert!(!fixture.report_file(id).exists());
    }

    #[tokio::test]
    async fn a_report_with_an_undeletable_file_is_dequeued() {
        let fixture = Fixture::new();
        let ids = preloaded(&fixture, &["a"]).await;
        let mut uploader = fixture.uploader().await;
        let entry = QueueEntry {
            id: ids[0],
            job: Job::Report(report("a").metadata),
            attempts: 0,
            next_attempt_at: None,
        };
        // a directory where the report file should be can't be deleted as a file
        files::delete(&fixture.report_file(ids[0])).await.unwrap();
        dirs::create(&fixture.layout.reports().subdir(ids[0].to_string()))
            .await
            .unwrap();

        uploader.finish_attempt(entry, Ok(())).await;

        assert!(fixture.queued_on_disk().await.is_empty());
    }

    #[tokio::test]
    async fn retryable_errors_back_off_within_bounds() {
        let fixture = Fixture::new();
        for _ in 0..11 {
            fixture.sender.push(Step::Server);
        }
        let mut uploader = fixture.uploader().await;
        uploader.enqueue_report(&report("a")).await.unwrap();

        for expected in [10, 20, 40, 80, 160, 320, 640, 1280, 2560, 3600, 3600] {
            run_next_attempt(&mut uploader).await;
            assert_backoff(&mut uploader, expected).await;
            fixture.advance_secs(expected);
        }
    }

    #[tokio::test]
    async fn network_errors_wait_a_flat_base() {
        let fixture = Fixture::new();
        for _ in 0..3 {
            fixture.sender.push(Step::Network);
        }
        let mut uploader = fixture.uploader().await;
        uploader.enqueue_report(&report("a")).await.unwrap();

        for _ in 0..3 {
            run_next_attempt(&mut uploader).await;
            assert_backoff(&mut uploader, 10).await;
            fixture.advance_secs(10);
        }
    }

    #[tokio::test]
    async fn network_errors_do_not_use_up_attempts() {
        let fixture = Fixture::new();
        for _ in 0..3 {
            fixture.sender.push(Step::Network);
        }
        let options = UploaderOptions {
            retry: RetryPolicy {
                attempts: 1,
                ..RetryPolicy::default()
            },
            ..UploaderOptions::default()
        };
        let mut uploader = fixture.uploader_with(options).await;
        uploader.enqueue_report(&report("a")).await.unwrap();

        for _ in 0..3 {
            run_next_attempt(&mut uploader).await;
            fixture.advance_secs(10);
        }
        run_next_attempt(&mut uploader).await;

        assert_eq!(fixture.sent(), strings(&["a"; 4]));
    }

    #[tokio::test]
    async fn each_report_backs_off_on_its_own() {
        let fixture = Fixture::new();
        fixture.sender.push(Step::Server);
        fixture.sender.push(Step::Ok);
        fixture.sender.push(Step::Server);
        preloaded(&fixture, &["a", "b"]).await;
        let mut uploader = fixture.uploader().await;

        // `a` fails and waits at the tail while `b` is sent
        run_next_attempt(&mut uploader).await;
        run_next_attempt(&mut uploader).await;
        assert_backoff(&mut uploader, 10).await;
        fixture.advance_secs(10);
        run_next_attempt(&mut uploader).await;
        assert_backoff(&mut uploader, 20).await;
        fixture.advance_secs(20);
        run_next_attempt(&mut uploader).await;

        assert_eq!(fixture.sent(), strings(&["a", "b", "a", "a"]));
    }

    #[tokio::test]
    async fn terminal_rejection_is_dropped_not_retried() {
        let fixture = Fixture::new();
        fixture.sender.push(Step::Terminal);
        let mut uploader = fixture.uploader().await;
        let id = uploader.enqueue_report(&report("a")).await.unwrap();

        run_next_attempt(&mut uploader).await;

        assert_empty(&mut uploader).await;
        assert!(!fixture.report_file(id).exists());
    }

    #[tokio::test]
    async fn a_report_out_of_attempts_is_dropped() {
        let fixture = Fixture::new();
        for _ in 0..3 {
            fixture.sender.push(Step::Server);
        }
        let options = UploaderOptions {
            retry: RetryPolicy {
                attempts: 3,
                ..RetryPolicy::default()
            },
            ..UploaderOptions::default()
        };
        let mut uploader = fixture.uploader_with(options).await;
        uploader.enqueue_report(&report("a")).await.unwrap();

        for wait in [10, 20] {
            run_next_attempt(&mut uploader).await;
            fixture.advance_secs(wait);
        }
        run_next_attempt(&mut uploader).await;

        assert_eq!(fixture.sent(), strings(&["a"; 3]));
        assert_empty(&mut uploader).await;
    }

    #[tokio::test]
    async fn a_report_offline_for_weeks_is_kept() {
        let fixture = Fixture::new();
        fixture.sender.push(Step::Network);
        fixture.advance(TimeDelta::days(89));
        let mut uploader = fixture.uploader().await;
        uploader.enqueue_report(&report("a")).await.unwrap();

        run_next_attempt(&mut uploader).await;

        assert_backoff(&mut uploader, 10).await;
    }

    #[tokio::test]
    async fn a_report_unsent_past_the_age_backstop_is_dropped() {
        let fixture = Fixture::new();
        fixture.sender.push(Step::Network);
        fixture.advance(TimeDelta::days(90));
        let mut uploader = fixture.uploader().await;
        uploader.enqueue_report(&report("a")).await.unwrap();

        run_next_attempt(&mut uploader).await;

        assert_empty(&mut uploader).await;
    }

    #[tokio::test]
    async fn a_failing_report_past_the_age_cap_is_dropped() {
        let fixture = Fixture::new();
        fixture.sender.push(Step::Server);
        fixture.advance(TimeDelta::days(90));
        let mut uploader = fixture.uploader().await;
        uploader.enqueue_report(&report("a")).await.unwrap();

        run_next_attempt(&mut uploader).await;

        assert_empty(&mut uploader).await;
    }

    #[tokio::test]
    async fn an_invalidation_ages_from_when_it_was_made() {
        let fixture = Fixture::new();
        fixture.sender.push(Step::Network);
        fixture.advance(TimeDelta::days(100));
        let mut uploader = fixture.uploader().await;
        let invalidation = invalidation_at(received_at() + TimeDelta::days(99));
        uploader.enqueue_invalidation(invalidation).await.unwrap();

        run_next_attempt(&mut uploader).await;

        assert_backoff(&mut uploader, 10).await;
    }
}
