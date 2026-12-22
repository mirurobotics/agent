//! The calibration uploader actor: drain order, serving intake while busy
//! or backing off, keeping the latest store in step with the queue for
//! reports and invalidations, and shutdown. `UploaderImpl`'s queue, storage
//! and retry rules are unit-tested in `uploader_impl.rs`.

// standard crates
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

// internal crates
use crate::mocks::calibration_sender::{MockCalibrationSender, Step};
use crate::mocks::error::SleepController;
use crate::test_utils::calibrations::{
    latest_cals_layout, latest_store, layout, received_at, report,
};
use crate::test_utils::filesys::access::make_read_only;
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::calibrations::{
    latest, CalibrationsErr, Filter, Invalidation, Job, LatestStore, Queue, QueueSnapshotFile,
    ReportMetadata, Uploader, UploaderArgs, UploaderOptions,
};
use miru_daemon::disk::layout::{CalibrationsLayout, LatestCalsLayout};
use miru_daemon::filesys::{dirs, files, File, PathExt, WriteOptions};
use miru_daemon::queue::Persistence;

// external crates
use chrono::{DateTime, TimeDelta, Utc};
use futures::future::BoxFuture;
use futures::FutureExt;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use uuid::Uuid;

const HANG_GUARD: Duration = Duration::from_secs(60);

struct Harness {
    dir: test_dirs::TempDir,
    layout: CalibrationsLayout,
    latest_layout: LatestCalsLayout,
    sender: Arc<MockCalibrationSender>,
    started: mpsc::UnboundedReceiver<()>,
    sleep: Arc<SleepController>,
    clock: Arc<Mutex<DateTime<Utc>>>,
    uploader: Option<Uploader>,
    store: Option<LatestStore>,
    handle: Option<JoinHandle<()>>,
}

impl Harness {
    fn new() -> Self {
        let dir = test_dirs::temp("cal_uploader_test").unwrap();
        let layout = layout(&dir);
        let latest_layout = latest_cals_layout(&dir);
        let (sender, started) = MockCalibrationSender::new();
        Self {
            dir,
            layout,
            latest_layout,
            sender,
            started,
            sleep: Arc::new(SleepController::new()),
            clock: Arc::new(Mutex::new(received_at())),
            uploader: None,
            store: None,
            handle: None,
        }
    }

    async fn queued_on_disk(&self) -> usize {
        Queue::from_snapshot(1000, self.snapshot_file().await, Persistence::Durable).len()
    }

    async fn spawn(&mut self) {
        self.spawn_with(UploaderOptions::default()).await;
    }

    async fn spawn_with(&mut self, options: UploaderOptions) {
        let snapshot_file = Some(self.snapshot_file().await);
        let latest = latest_store(&self.dir, latest::DEFAULT_CAPACITY).await;
        let args = UploaderArgs {
            snapshot_file,
            reports: self.layout.reports(),
            latest: latest.clone(),
            sender: self.sender.clone(),
            options,
            sleep_fn: self.sleep_fn(),
            now_fn: self.now_fn(),
        };
        let (uploader, handle) = Uploader::spawn(64, args);
        self.uploader = Some(uploader);
        self.store = Some(latest);
        self.handle = Some(handle);
    }

    async fn snapshot_file(&self) -> QueueSnapshotFile {
        QueueSnapshotFile::new_with_default(self.layout.queue(), Default::default())
            .await
            .unwrap()
    }

    fn sleep_fn(&self) -> impl Fn(Duration) -> BoxFuture<'static, ()> + Send + 'static {
        let sleep = self.sleep.sleep_fn();
        let clock = self.clock.clone();
        move |wait| {
            let slept = sleep(wait);
            let clock = clock.clone();
            async move {
                slept.await;
                *clock.lock().unwrap() += TimeDelta::from_std(wait).unwrap();
            }
            .boxed()
        }
    }

    fn now_fn(&self) -> impl Fn() -> DateTime<Utc> + Send + Sync + 'static {
        let clock = self.clock.clone();
        move || *clock.lock().unwrap()
    }

    async fn report(&self, slug: &str) {
        guard(self.uploader().report(report(slug))).await.unwrap();
    }

    async fn latest_entries(&self) -> Vec<ReportMetadata> {
        let store = self.store.as_ref().expect("spawned");
        store.list(&Filter::default()).await.unwrap()
    }

    fn report_file(&self, id: Uuid) -> File {
        self.layout.reports().file(&id.to_string())
    }

    async fn await_sleep(&self) {
        guard(self.sleep.await_sleep()).await;
    }

    fn sleeps_secs(&self) -> Vec<u64> {
        let sleeps = self.sleep.attempted_sleeps();
        sleeps.iter().map(Duration::as_secs).collect()
    }

    async fn await_started(&mut self) {
        guard(self.started.recv()).await.unwrap();
    }

    async fn await_drained(&self, sent: &[&str]) {
        eventually(|| async {
            self.sender.sent() == strings(sent) && self.num_queued_uploads().await == 0
        })
        .await;
    }

    async fn num_queued_uploads(&self) -> usize {
        guard(self.uploader().num_queued_uploads()).await.unwrap()
    }

    async fn stop(&mut self) {
        guard(self.uploader().shutdown()).await.unwrap();
        guard(self.handle.take().unwrap()).await.unwrap();
    }

    fn uploader(&self) -> &Uploader {
        self.uploader.as_ref().expect("spawned")
    }
}

#[tokio::test]
async fn startup_prunes_orphaned_report_files() {
    let mut harness = Harness::new();
    let ids = preloaded(&harness, &["a"]).await;
    let orphan = harness.report_file(Uuid::new_v4());
    files::write_string(&orphan, "{}", WriteOptions::OVERWRITE_ATOMIC)
        .await
        .unwrap();
    let (_hold, hang) = oneshot::channel();
    harness.sender.push(Step::Hang(hang));

    harness.spawn().await;

    harness.await_started().await;
    assert!(!orphan.exists());
    assert!(harness.report_file(ids[0]).exists());
}

#[tokio::test]
async fn drains_reports_buffered_before_start_in_order() {
    let mut harness = Harness::new();
    preloaded(&harness, &["a", "b", "c"]).await;

    harness.spawn().await;

    harness.await_drained(&["a", "b", "c"]).await;
    assert!(dirs::files(&harness.layout.reports())
        .await
        .unwrap()
        .is_empty());
    assert!(harness.sleeps_secs().is_empty());
}

#[tokio::test]
async fn intake_wakes_an_idle_uploader() {
    let mut harness = Harness::new();
    harness.spawn().await;
    assert_eq!(harness.num_queued_uploads().await, 0);

    harness.report("a").await;

    harness.await_started().await;
    harness.await_drained(&["a"]).await;
}

#[tokio::test]
async fn intake_is_served_during_an_upload() {
    let mut harness = Harness::new();
    let (release, hang) = oneshot::channel();
    harness.sender.push(Step::Hang(hang));
    harness.spawn().await;
    harness.report("a").await;
    harness.await_started().await;

    harness.report("b").await;
    assert_eq!(harness.num_queued_uploads().await, 2);

    release.send(()).unwrap();
    harness.await_drained(&["a", "b"]).await;
}

#[tokio::test]
async fn a_failed_store_write_queues_nothing() {
    let mut harness = Harness::new();
    // lint:allow(funccomment) — a report left queued would hang here
    let (_hold, hang) = oneshot::channel();
    harness.sender.push(Step::Hang(hang));
    harness.spawn().await;
    test_dirs::block_with_file(&harness.latest_layout.contents()).await;

    let err = guard(harness.uploader().report(report("a")))
        .await
        .unwrap_err();

    assert!(matches!(err, CalibrationsErr::FileSysErr(_)), "{err:?}");
    assert_eq!(harness.num_queued_uploads().await, 0);
    assert_eq!(harness.queued_on_disk().await, 0);
    assert!(dirs::files(&harness.layout.reports())
        .await
        .unwrap()
        .is_empty());
    assert!(harness.sender.sent().is_empty());
}

#[tokio::test]
async fn a_rejected_report_is_not_stored() {
    let mut harness = Harness::new();
    let (_hold, hang) = oneshot::channel();
    harness.sender.push(Step::Hang(hang));
    let options = UploaderOptions {
        capacity: 1,
        ..UploaderOptions::default()
    };
    harness.spawn_with(options).await;
    harness.report("a").await;

    let err = guard(harness.uploader().report(report("b")))
        .await
        .unwrap_err();

    assert!(matches!(err, CalibrationsErr::QueueFullErr(_)), "{err:?}");
    assert_eq!(harness.latest_entries().await, [report("a").metadata]);
}

#[tokio::test]
async fn an_oversized_report_is_not_stored() {
    let mut harness = Harness::new();
    let options = UploaderOptions {
        max_report_bytes: 1,
        ..UploaderOptions::default()
    };
    harness.spawn_with(options).await;

    let err = guard(harness.uploader().report(report("a")))
        .await
        .unwrap_err();

    assert!(matches!(err, CalibrationsErr::TooLargeErr(_)), "{err:?}");
    assert_eq!(harness.num_queued_uploads().await, 0);
    assert!(harness.latest_entries().await.is_empty());
}

#[tokio::test]
async fn an_invalidation_is_stored_and_uploaded() {
    let mut harness = Harness::new();
    harness.spawn().await;
    harness.report("a").await;
    harness.await_drained(&["a"]).await;
    let report_id = report("a").metadata.report_id;

    invalidate(&harness, report_id).await.unwrap();

    let invalidated = ReportMetadata {
        invalidated_at: Some(invalidated_at()),
        ..report("a").metadata
    };
    assert_eq!(harness.latest_entries().await, [invalidated]);
    eventually(|| async {
        harness.sender.invalidations() == [invalidation(report_id)]
            && harness.num_queued_uploads().await == 0
    })
    .await;
}

#[tokio::test]
async fn an_invalidation_of_a_non_entry_is_still_uploaded() {
    let mut harness = Harness::new();
    harness.spawn().await;
    harness.report("a").await;
    harness.await_drained(&["a"]).await;
    let report_id = Uuid::new_v4();

    invalidate(&harness, report_id).await.unwrap();

    assert_eq!(harness.latest_entries().await, [report("a").metadata]);
    eventually(|| async { harness.sender.invalidations() == [invalidation(report_id)] }).await;
}

#[tokio::test]
async fn a_full_queue_leaves_the_entry_valid() {
    let mut harness = Harness::new();
    let (_hold, hang) = oneshot::channel();
    harness.sender.push(Step::Hang(hang));
    let options = UploaderOptions {
        capacity: 1,
        ..UploaderOptions::default()
    };
    harness.spawn_with(options).await;
    harness.report("a").await;

    let err = invalidate(&harness, report("a").metadata.report_id)
        .await
        .unwrap_err();

    assert!(matches!(err, CalibrationsErr::QueueFullErr(_)), "{err:?}");
    assert_eq!(harness.latest_entries().await, [report("a").metadata]);
}

#[tokio::test]
async fn a_failed_store_write_keeps_the_invalidation_queued() {
    let mut harness = Harness::new();
    harness.spawn().await;
    harness.report("a").await;
    harness.await_drained(&["a"]).await;
    let report_id = report("a").metadata.report_id;
    let _read_only = make_read_only(&harness.latest_layout.root);

    let err = invalidate(&harness, report_id).await.unwrap_err();

    assert!(matches!(err, CalibrationsErr::FileSysErr(_)), "{err:?}");
    assert_eq!(harness.latest_entries().await, [report("a").metadata]);
    eventually(|| async { harness.sender.invalidations() == [invalidation(report_id)] }).await;
}

#[tokio::test]
async fn a_new_report_is_sent_while_another_backs_off() {
    let mut harness = Harness::new();
    harness.sender.push(Step::Server);
    harness.spawn().await;
    harness.report("a").await;
    harness.await_sleep().await;

    harness.report("b").await;

    eventually(|| async { harness.sender.sent() == strings(&["a", "b"]) }).await;
    harness.await_sleep().await;
    harness.sleep.release().await;
    harness.await_drained(&["a", "b", "a"]).await;
    assert_eq!(harness.sleeps_secs(), [10, 10]);
}

#[tokio::test]
async fn shutdown_mid_upload_keeps_the_report_for_replay() {
    let mut harness = Harness::new();
    let (_hold, hang) = oneshot::channel();
    harness.sender.push(Step::Hang(hang));
    harness.spawn().await;
    harness.report("a").await;
    harness.await_started().await;

    harness.stop().await;

    assert_eq!(harness.queued_on_disk().await, 1);
    harness.spawn().await;
    harness.await_drained(&["a", "a"]).await;
    let id = report("a").metadata.report_id;
    assert_eq!(
        harness.sender.report_ids(),
        [id, id],
        "a resend should keep its report_id so the control plane records it once"
    );
}

#[tokio::test]
async fn shutdown_during_a_backoff() {
    let mut harness = Harness::new();
    harness.sender.push(Step::Server);
    harness.spawn().await;
    harness.report("a").await;
    harness.await_sleep().await;

    harness.stop().await;

    assert_eq!(harness.queued_on_disk().await, 1);
}

#[tokio::test]
async fn dropping_every_handle_stops_the_uploader() {
    let mut harness = Harness::new();
    harness.spawn().await;

    harness.uploader = None;

    guard(harness.handle.take().unwrap()).await.unwrap();
}

#[tokio::test]
async fn commands_after_shutdown_fail() {
    let mut harness = Harness::new();
    harness.spawn().await;
    harness.stop().await;

    let err = harness.uploader().report(report("a")).await.unwrap_err();

    assert!(
        matches!(err, CalibrationsErr::SendActorMessageErr(_)),
        "{err:?}"
    );
}

#[tokio::test]
async fn a_caller_giving_up_does_not_stop_the_uploader() {
    let mut harness = Harness::new();
    harness.spawn().await;

    assert!(
        harness
            .uploader()
            .num_queued_uploads()
            .now_or_never()
            .is_none(),
        "one poll should send the command without waiting for its reply"
    );

    harness.report("a").await;
    harness.await_drained(&["a"]).await;
}

#[tokio::test]
async fn a_command_queued_behind_shutdown_fails() {
    let mut harness = Harness::new();
    harness.spawn().await;

    let uploader = harness.uploader();
    let (stopped, enqueued) = tokio::join!(uploader.shutdown(), uploader.report(report("a")));

    stopped.unwrap();
    let err = enqueued.unwrap_err();
    assert!(
        matches!(err, CalibrationsErr::ReceiveActorMessageErr(_)),
        "{err:?}"
    );
    guard(harness.handle.take().unwrap()).await.unwrap();
    assert_eq!(harness.queued_on_disk().await, 0);
}

async fn eventually<F, Fut>(check: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = bool>,
{
    guard(async {
        while !check().await {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}

fn strings(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

async fn invalidate(harness: &Harness, report_id: Uuid) -> Result<(), CalibrationsErr> {
    guard(harness.uploader().invalidate(invalidation(report_id))).await
}

async fn guard<T>(future: impl Future<Output = T>) -> T {
    tokio::time::timeout(HANG_GUARD, future)
        .await
        .expect("timed out")
}

fn invalidation(report_id: Uuid) -> Invalidation {
    Invalidation {
        report_id,
        invalidated_at: invalidated_at(),
        reason: "power cycle".to_string(),
    }
}

fn invalidated_at() -> DateTime<Utc> {
    received_at() + TimeDelta::hours(1)
}

async fn preloaded(harness: &Harness, slugs: &[&str]) -> Vec<Uuid> {
    let mut queue = Queue::from_snapshot(1000, harness.snapshot_file().await, Persistence::Durable);
    let mut ids = Vec::with_capacity(slugs.len());
    for slug in slugs {
        let report = report(slug);
        let id = queue.enqueue(Job::Report(report.metadata)).await.unwrap();
        let file = harness.report_file(id);
        files::write_string(&file, &report.data, WriteOptions::OVERWRITE_ATOMIC)
            .await
            .unwrap();
        ids.push(id);
    }
    ids
}
