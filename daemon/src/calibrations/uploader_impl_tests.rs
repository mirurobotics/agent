// standard crates
use std::sync::{Arc, Mutex};
use std::time::Duration;

// internal crates
use crate::calibrations::uploader_impl::{NextAttempt, QueueEntry, UploaderImpl, UploaderOptions};
use crate::test_utils::{
    calibration_sender::{MockCalibrationSender, Step},
    calibrations::{layout, received_at, report, report_id},
    filesys::dirs as test_dirs,
};
use miru_daemon::calibrations::{Invalidation, Job, Queue, QueueSnapshotFile};
use miru_daemon::disk::layout::CalibrationsLayout;
use miru_daemon::filesys::{dirs, files, File, PathExt, WriteOptions};
use miru_daemon::queue::{Persistence, RetryPolicy};

// external crates
use chrono::{DateTime, TimeDelta, Utc};
use uuid::Uuid;

#[path = "uploader_impl_delivery_tests.rs"]
mod delivery;

#[path = "uploader_impl_enqueue_tests.rs"]
mod enqueue;

#[path = "uploader_impl_retry_tests.rs"]
mod retry;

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

    async fn snapshot_file(&self) -> QueueSnapshotFile {
        QueueSnapshotFile::new_with_default(self.layout.queue(), Default::default())
            .await
            .unwrap()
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

    fn advance_secs(&self, secs: u64) {
        self.advance(TimeDelta::seconds(secs as i64));
    }

    fn advance(&self, delta: TimeDelta) {
        *self.clock.lock().unwrap() += delta;
    }

    fn report_file(&self, id: Uuid) -> File {
        self.layout.reports().file(&id.to_string())
    }

    fn sent(&self) -> Vec<String> {
        self.sender.sent()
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

fn invalidation_at(invalidated_at: DateTime<Utc>) -> Invalidation {
    Invalidation {
        report_id: report_id("a"),
        invalidated_at,
        reason: "power cycle".to_string(),
    }
}

async fn assert_backoff(uploader: &mut TestUploader, secs: u64) {
    let wait = Duration::from_secs(secs);
    assert_eq!(uploader.next_attempt().await, NextAttempt::Backoff(wait));
}

async fn run_next_attempt(uploader: &mut TestUploader) {
    let next = uploader.next_attempt().await;
    let NextAttempt::Ready(entry) = next else {
        panic!("no report is due: {next:?}");
    };
    let result = uploader.attempt(&entry).await;
    uploader.finish_attempt(entry, result).await;
}

async fn assert_empty(uploader: &mut TestUploader) {
    assert_eq!(uploader.next_attempt().await, NextAttempt::Empty);
}

fn strings(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

async fn preloaded(fixture: &Fixture, slugs: &[&str]) -> Vec<Uuid> {
    let mut queue = Queue::from_snapshot(1000, fixture.snapshot_file().await, Persistence::Durable);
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
