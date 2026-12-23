// internal crates
use crate::data_uploads::retention::deleter_impl::tests::*;
use crate::filesys::{dirs, Dir};

mod enqueue {
    use super::*;
    use crate::data_uploads::retention::errors::{DeleteErr, EnqueueErr};

    #[tokio::test]
    async fn appends_the_job() {
        let tmp = temp_file(b"aaaa").await;
        let clock = StepClock::new(1000);
        let mut deleter = deleter(&clock);
        let job = make_job(tmp.file(), 1000, 0).await;

        deleter.enqueue(job.clone()).await.unwrap();

        assert_eq!(deleter.queue.entries(), [job]);
    }

    #[tokio::test]
    async fn persists_to_disk() {
        let dir = test_dirs::temp("delete-enqueue-persist").unwrap();
        let state_path = dir.file("delete_queue.json");
        let tmp = temp_file(b"aaaa").await;
        let clock = StepClock::new(1000);
        let mut deleter = DeleterImpl::new(DeleterArgs {
            now_fn: Arc::new(clock.now_fn()),
            snapshot_file: Some(snapshot_file(&state_path).await),
            ..DeleterArgs::default()
        });
        let job = make_job(tmp.file(), 1000, 500).await;
        deleter.enqueue(job.clone()).await.unwrap();
        drop(deleter);

        let restored = DeleterImpl::new(DeleterArgs {
            snapshot_file: Some(snapshot_file(&state_path).await),
            ..DeleterArgs::default()
        });
        assert_eq!(restored.queue.entries(), [job]);
    }

    #[tokio::test]
    async fn full_queue_returns_queue_full_err() {
        let tmp_a = temp_file(b"aaaa").await;
        let tmp_b = temp_file(b"bbbb").await;
        let clock = StepClock::new(1000);
        let mut deleter = DeleterImpl::new(DeleterArgs {
            now_fn: Arc::new(clock.now_fn()),
            queue_capacity: 1,
            ..DeleterArgs::default()
        });
        let first = make_job(tmp_a.file(), 1000, 0).await;
        deleter.enqueue(first.clone()).await.unwrap();

        let err = deleter
            .enqueue(make_job(tmp_b.file(), 1000, 0).await)
            .await
            .unwrap_err();
        let DeleteErr::EnqueueErr(EnqueueErr::QueueFullErr(full)) = err else {
            panic!("expected QueueFullErr, got: {err:?}");
        };
        assert_eq!(full.capacity, 1);
        assert_eq!(full.name, tmp_b.file().to_string());
    }

    #[tokio::test]
    async fn persist_failure_is_swallowed() {
        let dir = test_dirs::temp("delete-enqueue-persist-fail").unwrap();
        let state_path = dir.file("delete_queue.json");
        let tmp = temp_file(b"aaaa").await;
        let clock = StepClock::new(1000);
        let mut deleter = DeleterImpl::new(DeleterArgs {
            now_fn: Arc::new(clock.now_fn()),
            snapshot_file: Some(snapshot_file(&state_path).await),
            ..DeleterArgs::default()
        });

        files::delete(&state_path).await.unwrap();
        dirs::create(&Dir::new(state_path.path().clone()))
            .await
            .unwrap();

        let job = make_job(tmp.file(), 1000, 0).await;
        deleter.enqueue(job.clone()).await.unwrap();
        assert_eq!(deleter.queue.entries(), [job]);
    }
}

mod backoff {
    use super::*;

    const BACKOFF: cooldown::Backoff = cooldown::Backoff {
        base_secs: 10,
        growth_factor: 2,
        max_secs: 40,
    };

    #[tokio::test]
    async fn failure_defers_the_next_attempt() {
        let dir = test_dirs::temp("delete-backoff-defer").unwrap();
        let clock = StepClock::new(1000);
        let mut deleter = backoff_deleter(&clock, None).await;
        deleter
            .enqueue(undeletable_dir_job(&dir, at(1000)).await)
            .await
            .unwrap();

        deleter.sweep().await.unwrap();
        let entry = deleter.queue.queue_entries()[0].clone();
        assert_eq!(entry.attempts, 1);
        assert_eq!(
            entry.next_attempt_at,
            Some(DateTime::from_timestamp(1010, 0).unwrap())
        );

        clock.advance(9);
        deleter.sweep().await.unwrap();
        assert_eq!(deleter.queue.queue_entries()[0].attempts, 1);

        clock.advance(1);
        deleter.sweep().await.unwrap();
        assert_eq!(deleter.queue.queue_entries()[0].attempts, 2);
    }

    #[tokio::test]
    async fn the_delay_grows_and_caps() {
        let dir = test_dirs::temp("delete-backoff-growth").unwrap();
        let clock = StepClock::new(1000);
        let mut deleter = backoff_deleter(&clock, None).await;
        deleter
            .enqueue(undeletable_dir_job(&dir, at(1000)).await)
            .await
            .unwrap();

        let mut next_attempt_secs = 1000;
        for wait in [10, 20, 40, 40, 40] {
            deleter.sweep().await.unwrap();
            next_attempt_secs += wait;
            assert_eq!(
                deleter.queue.queue_entries()[0].next_attempt_at,
                Some(DateTime::from_timestamp(next_attempt_secs, 0).unwrap()),
                "after a {wait}s wait"
            );
            clock.advance(wait);
        }
    }

    #[tokio::test]
    async fn next_attempt_at_survives_a_reload() {
        let dir = test_dirs::temp("delete-backoff-reload").unwrap();
        let state_path = dir.file("delete_queue.json");
        let clock = StepClock::new(1000);
        let mut deleter = backoff_deleter(&clock, Some(&state_path)).await;
        deleter
            .enqueue(undeletable_dir_job(&dir, at(1000)).await)
            .await
            .unwrap();
        deleter.sweep().await.unwrap();
        drop(deleter);

        let restored = backoff_deleter(&clock, Some(&state_path)).await;

        assert_eq!(
            restored.queue.queue_entries()[0].next_attempt_at,
            Some(DateTime::from_timestamp(1010, 0).unwrap())
        );
    }

    #[tokio::test]
    async fn count_and_next_ready_agree_on_a_deferred_entry() {
        let dir = test_dirs::temp("delete-backoff-agree").unwrap();
        let clock = StepClock::new(1000);
        let mut deleter = backoff_deleter(&clock, None).await;
        deleter
            .enqueue(undeletable_dir_job(&dir, at(1000)).await)
            .await
            .unwrap();
        deleter.sweep().await.unwrap();

        let deferred = DateTime::from_timestamp(1005, 0).unwrap();
        assert_eq!(deleter.queue.count_ready(deferred), 0);
        assert!(deleter.queue.next_ready(deferred).is_none());

        let due = DateTime::from_timestamp(1010, 0).unwrap();
        assert_eq!(deleter.queue.count_ready(due), 1);
        assert!(deleter.queue.next_ready(due).is_some());
    }

    async fn backoff_deleter(clock: &StepClock, state_path: Option<&File>) -> DeleterImpl {
        let snapshot_file = match state_path {
            Some(path) => Some(snapshot_file(path).await),
            None => None,
        };
        DeleterImpl::new(DeleterArgs {
            now_fn: Arc::new(clock.now_fn()),
            backoff: BACKOFF,
            snapshot_file,
            ..DeleterArgs::default()
        })
    }
}

mod persistence {
    use super::*;

    #[tokio::test]
    async fn attempts_survive_a_restart() {
        let dir = test_dirs::temp("delete-attempts-restart").unwrap();
        let state_path = dir.file("delete_queue.json");
        let clock = StepClock::new(1000);
        let mut deleter = DeleterImpl::new(DeleterArgs {
            now_fn: Arc::new(clock.now_fn()),
            backoff: NO_BACKOFF,
            snapshot_file: Some(snapshot_file(&state_path).await),
            ..DeleterArgs::default()
        });
        deleter
            .enqueue(undeletable_dir_job(&dir, at(1000)).await)
            .await
            .unwrap();
        deleter.sweep().await.unwrap();
        deleter.sweep().await.unwrap();
        drop(deleter);

        let mut restored = DeleterImpl::new(DeleterArgs {
            attempts: 3,
            snapshot_file: Some(snapshot_file(&state_path).await),
            ..DeleterArgs::default()
        });
        assert_eq!(restored.queue.queue_entries()[0].attempts, 2);

        restored.sweep().await.unwrap();
        assert!(restored.queue.is_empty());
    }

    #[tokio::test]
    async fn dropped_entry_is_absent_from_persisted_snapshot() {
        let dir = test_dirs::temp("delete-attempts-drop-persist").unwrap();
        let state_path = dir.file("delete_queue.json");
        let clock = StepClock::new(1000);
        let mut deleter = DeleterImpl::new(DeleterArgs {
            now_fn: Arc::new(clock.now_fn()),
            attempts: 1,
            snapshot_file: Some(snapshot_file(&state_path).await),
            ..DeleterArgs::default()
        });
        deleter
            .enqueue(undeletable_dir_job(&dir, at(1000)).await)
            .await
            .unwrap();

        deleter.sweep().await.unwrap();
        drop(deleter);

        let restored = DeleterImpl::new(DeleterArgs {
            snapshot_file: Some(snapshot_file(&state_path).await),
            ..DeleterArgs::default()
        });
        assert!(restored.queue.is_empty());
    }
}
