// internal crates
use crate::data_uploads::retention::deleter_impl::tests::sweep::*;

// An embedded NUL makes metadata fail with InvalidInput on every
// platform, rather than a platform-dependent flavor of NotFound.
// The failure is counted like any other, not specially classified.
#[tokio::test]
async fn stat_failure_counts_an_attempt() {
    let invalid = File::new("invalid\0path");
    let clock = StepClock::new(1000);
    let mut deleter = deleter(&clock);
    deleter.enqueue(wedged_job(invalid)).await.unwrap();

    deleter.sweep().await.unwrap();

    assert_eq!(deleter.queue.queue_entries()[0].attempts, 1);
}

// ENOTDIR: the recorded path's parent is a file. Unix reports
// NotADirectory, which is counted like any other stat failure.
#[cfg(unix)]
#[tokio::test]
async fn parent_is_a_file_counts_an_attempt() {
    let parent = temp_file(b"not a dir").await;
    let child = File::new(parent.file().path().join("child"));
    let clock = StepClock::new(1000);
    let mut deleter = deleter(&clock);
    deleter.enqueue(wedged_job(child)).await.unwrap();

    deleter.sweep().await.unwrap();

    assert_eq!(deleter.queue.queue_entries()[0].attempts, 1);
}

// EISDIR: the recorded path is a directory, so the hash read fails;
// the pass must count an attempt and keep going, not panic.
#[tokio::test]
async fn hash_failure_counts_an_attempt() {
    let dir = test_dirs::temp("delete-hash-eisdir").unwrap();
    let clock = StepClock::new(1000);
    let mut deleter = deleter(&clock);
    let job = Job {
        mtime: at(1),
        ..undeletable_dir_job(&dir, at(1000)).await
    };
    let target = job.file.clone();
    deleter.enqueue(job).await.unwrap();

    deleter.sweep().await.unwrap();

    assert_eq!(deleter.queue.queue_entries()[0].attempts, 1);
    assert!(target.exists());
}

// EISDIR: the recorded path is a directory and unlink refuses
// directories, so files::delete fails at the unlink step.
#[tokio::test]
async fn unlink_failure_counts_an_attempt() {
    let dir = test_dirs::temp("delete-eisdir").unwrap();
    let clock = StepClock::new(1000);
    let mut deleter = deleter(&clock);
    let job = undeletable_dir_job(&dir, at(1000)).await;
    let target = job.file.clone();
    deleter.enqueue(job).await.unwrap();

    deleter.sweep().await.unwrap();

    assert_eq!(deleter.queue.queue_entries()[0].attempts, 1);
    assert!(target.exists());
}

#[tokio::test]
async fn counted_failure_increments_attempts() {
    let dir = test_dirs::temp("delete-attempts-counted").unwrap();
    let clock = StepClock::new(1000);
    let mut deleter = deleter(&clock);
    deleter
        .enqueue(undeletable_dir_job(&dir, at(1000)).await)
        .await
        .unwrap();

    deleter.sweep().await.unwrap();
    assert_eq!(deleter.queue.queue_entries()[0].attempts, 1);
    assert_eq!(deleter.queue.len(), 1);

    deleter.sweep().await.unwrap();
    assert_eq!(deleter.queue.queue_entries()[0].attempts, 2);
}

#[tokio::test]
async fn attempt_cap_drops_job() {
    let dir = test_dirs::temp("delete-attempts-cap").unwrap();
    let clock = StepClock::new(1000);
    let mut deleter = DeleterImpl::new(DeleterArgs {
        now_fn: Arc::new(clock.now_fn()),
        attempts: 3,
        backoff: NO_BACKOFF,
        ..DeleterArgs::default()
    });
    deleter
        .enqueue(undeletable_dir_job(&dir, at(1000)).await)
        .await
        .unwrap();

    deleter.sweep().await.unwrap();
    assert!(!deleter.queue.is_empty());
    deleter.sweep().await.unwrap();
    assert!(!deleter.queue.is_empty());

    deleter.sweep().await.unwrap();
    assert!(deleter.queue.is_empty());
}

#[tokio::test]
async fn default_attempts_is_ten() {
    assert_eq!(DeleterArgs::default().attempts, 10);

    let dir = test_dirs::temp("delete-attempts-default").unwrap();
    let clock = StepClock::new(1000);
    let mut deleter = deleter(&clock);
    deleter
        .enqueue(undeletable_dir_job(&dir, at(1000)).await)
        .await
        .unwrap();

    for i in 1..=10 {
        deleter.sweep().await.unwrap();
        assert_eq!(deleter.queue.is_empty(), i == 10, "after sweep {i}");
    }
}
