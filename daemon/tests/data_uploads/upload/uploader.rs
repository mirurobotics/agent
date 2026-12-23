// standard crates
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

// internal crates
use crate::mocks::{
    deleter::{MockDeleter, MockStep as DeleterStep},
    upload_executor::{MockStep, MockUploadExecutor},
};
use crate::test_utils::upload::make_job;
use miru_daemon::data_uploads::retention::Job as DeleteJob;
use miru_daemon::data_uploads::upload::errors::{EnqueueErr, ExecutorErr};
use miru_daemon::data_uploads::upload::{
    Job, QueueSnapshotFile, UploadErr, Uploader, UploaderExt, UploaderOptions,
};
use miru_daemon::errors::Error;
use miru_daemon::models::FileRuleRetention;
use miru_daemon::queue::RetryPolicy;

// external crates
use chrono::{DateTime, TimeDelta, Utc};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::timeout;

#[path = "uploader_retries.rs"]
mod retries;

#[path = "uploader_shutdown.rs"]
mod shutdown;

#[path = "uploader_network_failure.rs"]
mod network_failure;

const TEST_TIMEOUT: Duration = Duration::from_secs(5);

#[tokio::test]
async fn processes_enqueued_job() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    let (uploader, handle) = spawn_uploader(mock.clone());
    let job = make_job("a.log");

    timed(uploader.enqueue(job.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();

    assert_eq!(mock.recorded_calls(), vec![job]);
    assert_eq!(timed(uploader.len()).await.unwrap(), 0);

    timed(uploader.shutdown()).await.unwrap();
    timed(handle).await.unwrap();
}

#[tokio::test]
async fn in_flight_job_holds_its_capacity_slot() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    let (release_tx, release_rx) = oneshot::channel();
    mock.push_step(MockStep::Hang(release_rx));
    mock.push_step(MockStep::Ok);
    let options = UploaderOptions {
        queue_capacity: 1,
        ..Default::default()
    };
    let (uploader, handle, _sleeps) = spawn_with_test_clock(mock.clone(), options);
    let job_a = make_job("a.log");

    timed(uploader.enqueue(job_a.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    let err = timed(uploader.enqueue(make_job("b.log")))
        .await
        .unwrap_err();
    assert!(
        matches!(err, UploadErr::EnqueueErr(EnqueueErr::QueueFullErr(_))),
        "expected QueueFullErr, got: {err:?}"
    );

    release_tx.send(scripted_err()).unwrap();
    timed(started_rx.recv()).await.unwrap();

    timed(uploader.shutdown()).await.unwrap();
    timed(handle).await.unwrap();
    assert_eq!(mock.recorded_calls(), vec![job_a.clone(), job_a]);
}

#[tokio::test]
async fn waiting_job_is_skipped_and_enqueue_wakes_idle_wait() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::Err);
    mock.push_step(MockStep::Ok);
    let (uploader, handle) = spawn_frozen(mock.clone(), UploaderOptions::default());
    let job_a = make_job("a.log");
    let job_b = make_job("b.log");

    timed(uploader.enqueue(job_a.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    timed(uploader.enqueue(job_b.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    assert_eq!(timed(uploader.len()).await.unwrap(), 1);

    timeout(Duration::from_secs(1), uploader.shutdown())
        .await
        .expect("shutdown timed out awaiting the idle wait")
        .unwrap();
    timed(handle).await.unwrap();
    assert_eq!(mock.recorded_calls(), vec![job_a, job_b]);
}

#[tokio::test]
async fn arc_handle_delegates_to_uploader() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    let (uploader, handle) = spawn_uploader(mock.clone());
    let uploader = Arc::new(uploader);
    let job = make_job("a.log");

    timed(uploader.enqueue(job.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    assert_eq!(timed(uploader.len()).await.unwrap(), 0);

    timed(uploader.shutdown()).await.unwrap();
    timed(handle).await.unwrap();
    assert_eq!(mock.recorded_calls(), vec![job]);
}

#[tokio::test]
async fn len_reports_queued_jobs() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    let (release_tx, release_rx) = oneshot::channel();
    mock.push_step(MockStep::Hang(release_rx));
    let (uploader, handle) = spawn_uploader(mock.clone());

    timed(uploader.enqueue(make_job("a.log"))).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    timed(uploader.enqueue(make_job("b.log"))).await.unwrap();
    timed(uploader.enqueue(make_job("c.log"))).await.unwrap();

    assert_eq!(timed(uploader.len()).await.unwrap(), 3);

    release_tx.send(Ok(())).unwrap();
    timed(uploader.shutdown()).await.unwrap();
    timed(handle).await.unwrap();
}

#[path = "uploader_retention_producer.rs"]
mod retention_producer;

#[path = "uploader_durability.rs"]
mod durability;

#[test]
fn default_options_retry_for_hours() {
    let options = UploaderOptions::default();
    assert_eq!(options.retry.attempts, 30);
    assert_eq!(options.retry.backoff.max_secs, 3600);
}

fn spawn_frozen(
    mock: Arc<MockUploadExecutor>,
    options: UploaderOptions,
) -> (Uploader, JoinHandle<()>) {
    let epoch = Utc::now();
    Uploader::spawn(
        16,
        mock,
        MockDeleter::new(),
        options,
        None,
        |_: Duration| std::future::pending::<()>(),
        move || epoch,
    )
    .unwrap()
}

fn spawn_with_test_clock(
    mock: Arc<MockUploadExecutor>,
    options: UploaderOptions,
) -> (Uploader, JoinHandle<()>, Arc<Mutex<Vec<Duration>>>) {
    let (uploader, handle, sleeps, _clock) =
        spawn_with_deleter(mock, MockDeleter::new(), options, None);
    (uploader, handle, sleeps)
}

#[allow(clippy::type_complexity)]
fn spawn_with_deleter(
    mock: Arc<MockUploadExecutor>,
    deleter: Arc<MockDeleter>,
    options: UploaderOptions,
    snapshot: Option<QueueSnapshotFile>,
) -> (
    Uploader,
    JoinHandle<()>,
    Arc<Mutex<Vec<Duration>>>,
    Arc<Mutex<DateTime<Utc>>>,
) {
    let clock = Arc::new(Mutex::new(Utc::now()));
    let sleeps: Arc<Mutex<Vec<Duration>>> = Arc::new(Mutex::new(Vec::new()));
    let now_clock = clock.clone();
    let now_fn = move || *now_clock.lock().unwrap();
    let recorded = sleeps.clone();
    let sleep_clock = clock.clone();
    let sleep_fn = move |duration: Duration| {
        recorded.lock().unwrap().push(duration);
        *sleep_clock.lock().unwrap() += TimeDelta::from_std(duration).unwrap();
        async {}
    };
    let (uploader, handle) =
        Uploader::spawn(16, mock, deleter, options, snapshot, sleep_fn, now_fn).unwrap();
    (uploader, handle, sleeps, clock)
}

// Hangs if a backoff entry is left waiting, since the no-op sleep never advances the clock.
fn spawn_uploader(mock: Arc<MockUploadExecutor>) -> (Uploader, JoinHandle<()>) {
    Uploader::spawn(
        16,
        mock,
        MockDeleter::new(),
        UploaderOptions::default(),
        None,
        |_: Duration| async {},
        Utc::now,
    )
    .unwrap()
}

// Shutting down before this races the completed upload, since the worker's select isn't biased.
async fn await_drained(uploader: &Uploader) {
    timed(async {
        while uploader.len().await.unwrap() > 0 {
            tokio::task::yield_now().await;
        }
    })
    .await;
}

async fn timed<T>(fut: impl Future<Output = T>) -> T {
    timeout(TEST_TIMEOUT, fut).await.expect("test timed out")
}

fn scripted_err() -> Result<(), UploadErr> {
    Err(UploadErr::ExecutorErr(ExecutorErr {
        source: Box::new(std::io::Error::other("scripted failure")),
        is_terminal: false,
        is_network_conn_err: false,
        trace: miru_daemon::trace!(),
    }))
}
