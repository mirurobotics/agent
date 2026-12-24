// standard crates
use std::future::{poll_fn, Future};
use std::task::Poll;

// internal crates
use crate::test_utils::{
    filesys::{dirs as test_dirs, files as test_files},
    retention::undeletable_dir_job,
};
use miru_daemon::actor::SpawnedActor;
use miru_daemon::cooldown;
use miru_daemon::data_uploads::retention::errors::EnqueueErr;
use miru_daemon::data_uploads::retention::{DeleteErr, Deleter, DeleterArgs, DeleterExt, Job};
use miru_daemon::filesys::{files, File, PathExt, WriteOptions};

// external crates
use chrono::{DateTime, Utc};

#[tokio::test]
async fn actor_round_trip() {
    let src = temp_file(b"hello world").await;
    let deleter_actor = spawn_deleter();
    let deleter = deleter_actor.handle;

    deleter.enqueue(make_job(src.file()).await).await.unwrap();
    assert_eq!(deleter.len().await.unwrap(), 1);

    deleter.sweep().await.unwrap();
    assert_eq!(deleter.len().await.unwrap(), 0);
    assert!(!src.file().exists());

    deleter.shutdown().await.unwrap();
    deleter_actor.worker_task.await.unwrap();
}

// A domain error crosses the actor boundary intact: the worker's dispatch
// plumbing must not flatten an inner Err into a successful send.
#[tokio::test]
async fn enqueue_on_full_queue_errors_through_the_handle() {
    let src_a = temp_file(b"hello world").await;
    let src_b = temp_file(b"other bytes").await;
    let deleter_actor = Deleter::spawn(
        16,
        DeleterArgs {
            queue_capacity: 1,
            ..DeleterArgs::default()
        },
    )
    .unwrap();
    let deleter = deleter_actor.handle;

    deleter.enqueue(make_job(src_a.file()).await).await.unwrap();
    let err = deleter
        .enqueue(make_job(src_b.file()).await)
        .await
        .unwrap_err();

    let DeleteErr::EnqueueErr(EnqueueErr::QueueFullErr(err)) = err else {
        panic!("expected QueueFullErr, got: {err:?}");
    };
    assert_eq!(err.capacity, 1);
    assert_eq!(err.name, src_b.file().to_string());
    assert_eq!(deleter.len().await.unwrap(), 1);

    deleter.shutdown().await.unwrap();
    deleter_actor.worker_task.await.unwrap();
}

#[tokio::test]
async fn enqueue_after_shutdown_errors() {
    let src = temp_file(b"hello world").await;
    let deleter_actor = spawn_deleter();
    let deleter = deleter_actor.handle;

    deleter.shutdown().await.unwrap();
    deleter_actor.worker_task.await.unwrap();

    let err = deleter
        .enqueue(make_job(src.file()).await)
        .await
        .unwrap_err();
    assert!(matches!(err, DeleteErr::SendActorMessageErr(_)));
}

#[tokio::test]
async fn command_pending_at_shutdown_returns_receive_err() {
    let deleter_actor = spawn_deleter();
    let deleter = deleter_actor.handle;

    let mut shutdown_fut = Box::pin(deleter.shutdown());
    poll_fn(|context| {
        assert!(shutdown_fut.as_mut().poll(context).is_pending());
        Poll::Ready(())
    })
    .await;
    drop(shutdown_fut);

    let err = deleter.len().await.unwrap_err();
    assert!(matches!(err, DeleteErr::ReceiveActorMessageErr(_)));
    deleter_actor.worker_task.await.unwrap();
}

// The attempt budget is enforced through the actor, not just in the
// single-threaded deleter: a job whose sweep keeps failing is given up on and
// leaves the queue. `sweep()` awaits the worker's response, so each sweep has
// completed before the following `len()` is asked for.
#[tokio::test]
async fn wedged_job_is_given_up_on_through_the_actor() {
    let dir = test_dirs::temp("delete-actor-wedged").unwrap();
    let no_backoff = cooldown::Backoff {
        base_secs: 0,
        growth_factor: 2,
        max_secs: 0,
    };
    let deleter_actor = Deleter::spawn(
        16,
        DeleterArgs {
            attempts: 2,
            backoff: no_backoff,
            ..DeleterArgs::default()
        },
    )
    .unwrap();
    let deleter = deleter_actor.handle;

    deleter
        .enqueue(undeletable_dir_job(&dir, Utc::now()).await)
        .await
        .unwrap();
    assert_eq!(deleter.len().await.unwrap(), 1);

    deleter.sweep().await.unwrap();
    assert_eq!(deleter.len().await.unwrap(), 1);

    deleter.sweep().await.unwrap();
    assert_eq!(deleter.len().await.unwrap(), 0);

    deleter.shutdown().await.unwrap();
    deleter_actor.worker_task.await.unwrap();
}

fn spawn_deleter() -> SpawnedActor<Deleter> {
    Deleter::spawn(16, DeleterArgs::default()).unwrap()
}

async fn make_job(file: &File) -> Job {
    let now = Utc::now();
    Job {
        file: file.clone(),
        size: files::size(file).await.unwrap(),
        digest: files::sha256(file).await.unwrap(),
        mtime: DateTime::<Utc>::from(files::last_modified(file).await.unwrap()),
        first_observed_at: now,
        last_observed_at: now,
        ttl_secs: 0,
        file_rule_id: "rule_1".to_string(),
        deployment_id: "dpl_1".to_string(),
    }
}

async fn temp_file(contents: &[u8]) -> test_files::TempFile {
    let tmp = test_files::temp("delete-actor-test").unwrap();
    files::write_bytes(tmp.file(), contents, WriteOptions::OVERWRITE_NONATOMIC)
        .await
        .unwrap();
    tmp
}
