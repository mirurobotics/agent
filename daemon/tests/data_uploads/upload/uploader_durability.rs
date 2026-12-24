// internal crates
use super::*;
use crate::test_utils::{filesys::dirs as test_dirs, upload::upload_checkpoint};
use miru_daemon::data_uploads::upload::{QueueEntry, QueueSnapshot};
use miru_daemon::filesys::File;

#[tokio::test]
async fn job_stays_on_disk_during_attempt() {
    let dir = test_dirs::temp("uploader_durability").unwrap();
    let path = dir.to_dir().file("upload_queue.json");
    let (mock, mut started_rx) = MockUploadExecutor::new();
    let (release_tx, release_rx) = oneshot::channel();
    mock.push_step(MockStep::Hang(release_rx));
    let uploader_actor = spawn_persisted(mock.clone(), open(&path).await);
    let uploader = uploader_actor.handle;

    timed(uploader.enqueue(make_job("a.log"))).await.unwrap();
    timed(started_rx.recv()).await.unwrap();

    assert_eq!(on_disk(&path).await, vec!["sha256:a.log".to_string()]);

    release_tx.send(Ok(())).unwrap();
    timed(uploader.shutdown()).await.unwrap();
    timed(uploader_actor.worker_task).await.unwrap();
}

#[tokio::test]
async fn confirmed_job_leaves_disk() {
    let dir = test_dirs::temp("uploader_durability").unwrap();
    let path = dir.to_dir().file("upload_queue.json");
    let (mock, mut started_rx) = MockUploadExecutor::new();
    let (release_tx, release_rx) = oneshot::channel();
    mock.push_step(MockStep::Hang(release_rx));
    let uploader_actor = spawn_persisted(mock.clone(), open(&path).await);
    let uploader = uploader_actor.handle;

    timed(uploader.enqueue(make_job("a.log"))).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    release_tx.send(Ok(())).unwrap();
    await_drained(&uploader).await;

    assert!(on_disk(&path).await.is_empty());

    timed(uploader.shutdown()).await.unwrap();
    timed(uploader_actor.worker_task).await.unwrap();
}

#[tokio::test]
async fn shutdown_mid_attempt_leaves_job_queued() {
    let dir = test_dirs::temp("uploader_durability").unwrap();
    let path = dir.to_dir().file("upload_queue.json");
    let (mock, mut started_rx) = MockUploadExecutor::new();
    let (_release_tx, release_rx) = oneshot::channel();
    mock.push_step(MockStep::Hang(release_rx));
    let uploader_actor = spawn_persisted(mock.clone(), open(&path).await);
    let uploader = uploader_actor.handle;

    timed(uploader.enqueue(make_job("a.log"))).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    timed(uploader.shutdown()).await.unwrap();
    timed(uploader_actor.worker_task).await.unwrap();

    assert_eq!(on_disk(&path).await, vec!["sha256:a.log".to_string()]);
}

#[tokio::test]
async fn restart_resumes_the_interrupted_job() {
    let dir = test_dirs::temp("uploader_durability").unwrap();
    let path = dir.to_dir().file("upload_queue.json");
    let job = make_job("a.log");

    let (mock, mut started_rx) = MockUploadExecutor::new();
    let (_release_tx, release_rx) = oneshot::channel();
    mock.push_step(MockStep::Hang(release_rx));
    let uploader_actor = spawn_persisted(mock.clone(), open(&path).await);
    let uploader = uploader_actor.handle;
    timed(uploader.enqueue(job.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    timed(uploader.shutdown()).await.unwrap();
    timed(uploader_actor.worker_task).await.unwrap();

    let (mock2, mut started2_rx) = MockUploadExecutor::new();
    mock2.push_step(MockStep::Ok);
    let uploader2_actor = spawn_persisted(mock2.clone(), open(&path).await);
    let uploader2 = uploader2_actor.handle;
    timed(started2_rx.recv()).await.unwrap();
    await_drained(&uploader2).await;

    assert_eq!(mock2.recorded_calls(), vec![job]);
    assert!(on_disk(&path).await.is_empty());

    timed(uploader2.shutdown()).await.unwrap();
    timed(uploader2_actor.worker_task).await.unwrap();
}

#[tokio::test]
async fn saved_upload_reaches_disk_mid_attempt() {
    let dir = test_dirs::temp("uploader_durability").unwrap();
    let path = dir.to_dir().file("upload_queue.json");
    let (mock, mut started_rx) = MockUploadExecutor::new();
    let (_release_tx, release_rx) = oneshot::channel();
    mock.push_step(MockStep::PrepareThen(
        upload_checkpoint(),
        Box::new(MockStep::Hang(release_rx)),
    ));
    let uploader_actor = spawn_persisted(mock.clone(), open(&path).await);
    let uploader = uploader_actor.handle;

    timed(uploader.enqueue(make_job("a.log"))).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    timed(started_rx.recv()).await.unwrap();

    let saved = open(&path).await.read().entries[0].job.checkpoint.clone();
    assert_eq!(saved, Some(upload_checkpoint()));

    timed(uploader.shutdown()).await.unwrap();
    timed(uploader_actor.worker_task).await.unwrap();
}

#[tokio::test]
async fn failed_attempt_requeues_with_its_saved_upload() {
    let dir = test_dirs::temp("uploader_durability").unwrap();
    let path = dir.to_dir().file("upload_queue.json");
    let job = make_job("a.log");
    let (mock, _started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::PrepareThen(
        upload_checkpoint(),
        Box::new(MockStep::Err),
    ));
    mock.push_step(MockStep::Ok);
    let clocked = spawn_persisted_with_clock(mock.clone(), open(&path).await);
    let uploader = clocked.actor.handle;

    timed(uploader.enqueue(job.clone())).await.unwrap();
    await_drained(&uploader).await;

    let mut expected = job.clone();
    expected.checkpoint = Some(upload_checkpoint());
    assert_eq!(mock.recorded_calls(), vec![job, expected]);

    timed(uploader.shutdown()).await.unwrap();
    timed(clocked.actor.worker_task).await.unwrap();
}

#[tokio::test]
async fn terminal_failure_removes_job_from_disk() {
    let dir = test_dirs::temp("uploader_durability").unwrap();
    let path = dir.to_dir().file("upload_queue.json");
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::TerminalErr);
    let uploader_actor = spawn_persisted(mock.clone(), open(&path).await);
    let uploader = uploader_actor.handle;

    timed(uploader.enqueue(make_job("a.log"))).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    await_drained(&uploader).await;

    assert!(on_disk(&path).await.is_empty());

    timed(uploader.shutdown()).await.unwrap();
    timed(uploader_actor.worker_task).await.unwrap();
}

fn spawn_persisted(
    mock: Arc<MockUploadExecutor>,
    snapshot: QueueSnapshotFile,
) -> SpawnedActor<Uploader> {
    Uploader::spawn(
        16,
        mock,
        MockDeleter::new(),
        UploaderOptions::default(),
        Some(snapshot),
        |_: Duration| async {},
        Utc::now,
    )
    .unwrap()
}

async fn on_disk(path: &File) -> Vec<String> {
    open(path)
        .await
        .read()
        .entries
        .iter()
        .map(|entry| entry.job.digest.clone())
        .collect()
}

#[tokio::test]
async fn deadline_past_max_backoff_pulled_back_before_sleep() {
    let dir = test_dirs::temp("uploader_stranded").unwrap();
    let path = dir.to_dir().file("upload_queue.json");
    seed(&path, Utc::now() + TimeDelta::hours(48)).await;
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::Ok);

    let clocked = spawn_persisted_with_clock(mock.clone(), open(&path).await);
    let uploader = clocked.actor.handle;

    timed(started_rx.recv()).await.unwrap();
    assert_eq!(
        *clocked.sleeps.lock().unwrap(),
        vec![Duration::from_secs(3600)],
        "the stranded deadline should have been pulled back to the horizon"
    );

    timed(uploader.shutdown()).await.unwrap();
    timed(clocked.actor.worker_task).await.unwrap();
}

#[tokio::test]
async fn a_deadline_inside_the_max_backoff_is_left_alone() {
    let dir = test_dirs::temp("uploader_backoff_kept").unwrap();
    let path = dir.to_dir().file("upload_queue.json");
    seed(&path, Utc::now() + TimeDelta::seconds(60)).await;
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::Ok);

    let clocked = spawn_persisted_with_clock(mock.clone(), open(&path).await);
    let uploader = clocked.actor.handle;

    timed(started_rx.recv()).await.unwrap();
    let waited = clocked.sleeps.lock().unwrap().first().copied().unwrap();
    assert!(
        waited > Duration::from_secs(30) && waited <= Duration::from_secs(60),
        "an in-range backoff must be honored, waited {waited:?}"
    );

    timed(uploader.shutdown()).await.unwrap();
    timed(clocked.actor.worker_task).await.unwrap();
}

async fn seed(path: &File, deadline: DateTime<Utc>) -> Job {
    let job = make_job("stranded.log");
    let mut snapshot = open(path).await;
    snapshot
        .patch(QueueSnapshot {
            entries: vec![QueueEntry {
                id: uuid::Uuid::new_v4(),
                job: job.clone(),
                attempts: 1,
                next_attempt_at: Some(deadline),
            }],
        })
        .await
        .unwrap();
    job
}

fn spawn_persisted_with_clock(
    mock: Arc<MockUploadExecutor>,
    snapshot: QueueSnapshotFile,
) -> ClockedUploader {
    spawn_with_deleter(
        mock,
        MockDeleter::new(),
        UploaderOptions::default(),
        Some(snapshot),
    )
}

async fn open(path: &File) -> QueueSnapshotFile {
    QueueSnapshotFile::new_with_default(path.clone(), QueueSnapshot::default())
        .await
        .unwrap()
}
