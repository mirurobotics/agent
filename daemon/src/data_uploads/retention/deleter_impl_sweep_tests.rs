// internal crates
use crate::data_uploads::retention::deleter_impl::tests::*;

#[path = "deleter_impl_sweep_identity_tests.rs"]
mod sweep_identity;

#[path = "deleter_impl_sweep_failure_tests.rs"]
mod sweep_failure;

// Pins the walk's exactly-once guarantee: a not-due entry at the head
// is skipped in place and must not stop the pass — a due job
// behind it still deletes in the same sweep.
#[tokio::test]
async fn due_entry_behind_a_not_due_entry_is_still_swept() {
    let waiting = temp_file(b"aaaa").await;
    let due = temp_file(b"bbbb").await;
    let clock = StepClock::new(1000);
    let mut deleter = deleter(&clock);
    let waiting_job = make_job(waiting.file(), 1000, 500).await;
    deleter.enqueue(waiting_job.clone()).await.unwrap();
    deleter
        .enqueue(make_job(due.file(), 1000, 0).await)
        .await
        .unwrap();

    deleter.sweep().await.unwrap();

    assert!(!due.file().exists());
    assert!(waiting.file().exists());
    assert_eq!(deleter.queue.entries(), [waiting_job]);
}

// Same-path duplicates coexist in the queue (no dedup on enqueue);
// the safety argument is that a sweep resolves them: the first job
// deletes the file and the stale duplicate drops as already-gone in
// the same pass.
#[tokio::test]
async fn same_path_duplicate_resolves_in_one_sweep() {
    let tmp = temp_file(b"aaaa").await;
    let clock = StepClock::new(1000);
    let mut deleter = deleter(&clock);
    deleter
        .enqueue(make_job(tmp.file(), 900, 0).await)
        .await
        .unwrap();
    deleter
        .enqueue(make_job(tmp.file(), 1000, 0).await)
        .await
        .unwrap();

    deleter.sweep().await.unwrap();

    assert!(deleter.queue.is_empty());
    assert!(!tmp.file().exists());
}

#[tokio::test]
async fn positive_delay_entry_waits_for_ready_at() {
    let tmp = temp_file(b"aaaa").await;
    let clock = StepClock::new(1000);
    let mut deleter = deleter(&clock);
    let record = make_job(tmp.file(), 1000, 500).await;
    deleter.enqueue(record.clone()).await.unwrap();

    deleter.sweep().await.unwrap();
    clock.advance(499);
    deleter.sweep().await.unwrap();
    assert_eq!(deleter.queue.entries(), [record]);
    assert!(tmp.file().exists());

    clock.advance(1);
    deleter.sweep().await.unwrap();
    assert!(deleter.queue.is_empty());
    assert!(!tmp.file().exists());
}

#[tokio::test]
async fn zero_delay_entry_is_deleted_on_first_sweep() {
    let tmp = temp_file(b"aaaa").await;
    let clock = StepClock::new(1000);
    let mut deleter = deleter(&clock);
    deleter
        .enqueue(make_job(tmp.file(), 1000, 0).await)
        .await
        .unwrap();

    deleter.sweep().await.unwrap();

    assert!(deleter.queue.is_empty());
    assert!(!tmp.file().exists());
}

#[tokio::test]
async fn sweep_persists_the_drop_and_keeps_the_waiting_job() {
    let dir = test_dirs::temp("delete-sweep-persist").unwrap();
    let state_path = dir.file("delete_queue.json");
    let due = temp_file(b"aaaa").await;
    let waiting = temp_file(b"bbbb").await;
    let clock = StepClock::new(1000);
    let mut deleter = DeleterImpl::new(DeleterArgs {
        now_fn: Arc::new(clock.now_fn()),
        snapshot_file: Some(snapshot_file(&state_path).await),
        ..DeleterArgs::default()
    });
    let waiting_job = make_job(waiting.file(), 1000, 500).await;
    deleter
        .enqueue(make_job(due.file(), 1000, 0).await)
        .await
        .unwrap();
    deleter.enqueue(waiting_job.clone()).await.unwrap();

    deleter.sweep().await.unwrap();
    drop(deleter);

    let restored = DeleterImpl::new(DeleterArgs {
        snapshot_file: Some(snapshot_file(&state_path).await),
        ..DeleterArgs::default()
    });
    assert!(!due.file().exists());
    assert!(waiting.file().exists());
    assert_eq!(restored.queue.entries(), [waiting_job]);
}

// A not-due entry is never selected, so a sweep leaves it exactly
// where it is — same position, same id — even while a due entry
// behind it resolves and rewrites the snapshot.
#[tokio::test]
async fn not_due_entries_are_left_untouched() {
    let dir = test_dirs::temp("delete-sweep-not-due").unwrap();
    let state_path = dir.file("delete_queue.json");
    let waiting_a = temp_file(b"aaaa").await;
    let waiting_b = temp_file(b"bbbb").await;
    let due = temp_file(b"cccc").await;
    let clock = StepClock::new(1000);
    let mut deleter = DeleterImpl::new(DeleterArgs {
        now_fn: Arc::new(clock.now_fn()),
        snapshot_file: Some(snapshot_file(&state_path).await),
        ..DeleterArgs::default()
    });
    for job in [
        make_job(waiting_a.file(), 1000, 500).await,
        make_job(waiting_b.file(), 1000, 900).await,
        make_job(due.file(), 1000, 0).await,
    ] {
        deleter.enqueue(job).await.unwrap();
    }
    let before = snapshot_file(&state_path).await.read().entries.clone();

    deleter.sweep().await.unwrap();

    let after = snapshot_file(&state_path).await.read().entries.clone();
    assert_eq!(after, before[..2]);
    assert!(waiting_a.file().exists());
    assert!(waiting_b.file().exists());
    assert!(!due.file().exists());
}

#[tokio::test]
async fn successful_delete_clears_the_entry() {
    let dir = test_dirs::temp("delete-success-clears").unwrap();
    let state_path = dir.file("delete_queue.json");
    let tmp = temp_file(b"aaaa").await;
    let clock = StepClock::new(1000);
    let mut deleter = DeleterImpl::new(DeleterArgs {
        now_fn: Arc::new(clock.now_fn()),
        snapshot_file: Some(snapshot_file(&state_path).await),
        ..DeleterArgs::default()
    });
    deleter
        .enqueue(make_job(tmp.file(), 1000, 0).await)
        .await
        .unwrap();

    deleter.sweep().await.unwrap();

    assert!(deleter.queue.is_empty());
    assert!(!tmp.file().exists());
    drop(deleter);

    let restored = DeleterImpl::new(DeleterArgs {
        snapshot_file: Some(snapshot_file(&state_path).await),
        ..DeleterArgs::default()
    });
    assert!(restored.queue.is_empty());
}
