// internal crates
use crate::data_uploads::retention::deleter_impl::tests::sweep::*;

#[tokio::test]
async fn missing_file_is_dropped_as_success() {
    let tmp = temp_file(b"aaaa").await;
    let clock = StepClock::new(1000);
    let mut deleter = deleter(&clock);
    deleter
        .enqueue(make_job(tmp.file(), 1000, 0).await)
        .await
        .unwrap();
    files::delete(tmp.file()).await.unwrap();

    deleter.sweep().await.unwrap();

    assert!(deleter.queue.is_empty());
}

// Windows reports NotFound for a path beneath a file, so the entry is
// dropped as already gone.
#[cfg(windows)]
#[tokio::test]
async fn parent_is_a_file_is_treated_as_already_gone() {
    let parent = temp_file(b"not a dir").await;
    let child = File::new(parent.file().path().join("child"));
    let clock = StepClock::new(1000);
    let mut deleter = deleter(&clock);
    deleter.enqueue(wedged_job(child)).await.unwrap();

    deleter.sweep().await.unwrap();

    assert!(deleter.queue.is_empty());
}

#[tokio::test]
async fn size_changed_file_is_dropped_without_deleting() {
    let tmp = temp_file(b"aaaa").await;
    let clock = StepClock::new(1000);
    let mut deleter = deleter(&clock);
    deleter
        .enqueue(make_job(tmp.file(), 1000, 0).await)
        .await
        .unwrap();

    files::write_bytes(tmp.file(), b"aaaa-grown", WriteOptions::OVERWRITE_NONATOMIC)
        .await
        .unwrap();

    deleter.sweep().await.unwrap();

    assert!(deleter.queue.is_empty());
    assert!(tmp.file().exists());
}

#[tokio::test]
async fn mtime_changed_content_unchanged_is_deleted() {
    let tmp = temp_file(b"aaaa").await;
    let clock = StepClock::new(1000);
    let mut deleter = deleter(&clock);
    let mut record = make_job(tmp.file(), 1000, 0).await;
    record.mtime += chrono::Duration::seconds(1);
    deleter.enqueue(record).await.unwrap();

    deleter.sweep().await.unwrap();

    assert!(deleter.queue.is_empty());
    assert!(!tmp.file().exists());
}

#[tokio::test]
async fn mtime_and_content_changed_is_dropped() {
    let tmp = temp_file(b"aaaa").await;
    let clock = StepClock::new(1000);
    let mut deleter = deleter(&clock);
    let mut record = make_job(tmp.file(), 1000, 0).await;
    record.mtime = DateTime::from_timestamp(1, 0).unwrap();
    deleter.enqueue(record).await.unwrap();

    files::write_bytes(tmp.file(), b"bbbb", WriteOptions::OVERWRITE_NONATOMIC)
        .await
        .unwrap();

    deleter.sweep().await.unwrap();

    assert!(deleter.queue.is_empty());
    assert!(tmp.file().exists());
}

#[tokio::test]
async fn vanished_file_at_the_hash_step_is_already_gone() {
    let job = wedged_job(File::new("/nonexistent/miru-delete-test/a.log"));

    let outcome = DeleterImpl::check_digest_mismatch(&job).await;

    assert!(matches!(outcome, Some(SweepOutcome::AlreadyGone)));
}
