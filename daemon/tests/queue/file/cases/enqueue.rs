// internal crates
use super::*;

pub async fn appends_in_fifo_order<J: QueueJob>(make: fn(&str) -> J) {
    let mut queue = FileQueue::<J>::new(DEFAULT_CAPACITY);
    assert!(queue.is_empty());
    for name in ["a.log", "b.log", "c.log"] {
        enqueue(&mut queue, make(name)).await;
    }
    assert!(!queue.is_empty());
    assert_eq!(queue.len(), 3);

    assert_eq!(
        drain(&mut queue).await,
        jobs(make, &["a.log", "b.log", "c.log"])
    );
}

pub async fn persists<J: QueueJob>(tmp: &str, make: fn(&str) -> J) {
    let (_dir, path) = temp_path(tmp);

    {
        let mut queue = FileQueue::<J>::from_snapshot(
            DEFAULT_CAPACITY,
            open::<J>(&path).await,
            Persistence::BestEffort,
        );
        enqueue(&mut queue, make("a.log")).await;
        enqueue(&mut queue, make("b.log")).await;
    }

    let reloaded = FileQueue::<J>::from_snapshot(
        DEFAULT_CAPACITY,
        open::<J>(&path).await,
        Persistence::BestEffort,
    );
    assert_eq!(reloaded.len(), 2);
    assert_eq!(on_disk::<J>(&path).await, jobs(make, &["a.log", "b.log"]));
}

pub async fn duplicate_jobs_are_both_queued<J: QueueJob>(make: fn(&str) -> J) {
    let mut queue = FileQueue::<J>::new(DEFAULT_CAPACITY);
    let job = make("a.log");
    enqueue(&mut queue, job.clone()).await;
    enqueue(&mut queue, job).await;

    let first = queue.next_ready(now()).unwrap();
    queue.ack(first.id).await.unwrap();
    let second = queue.next_ready(now()).unwrap();
    assert_eq!(first.job, second.job);
    assert_ne!(first.id, second.id);
}

pub async fn starts_at_zero_attempts<J: QueueJob>(make: fn(&str) -> J) {
    let mut queue = FileQueue::<J>::new(DEFAULT_CAPACITY);
    enqueue(&mut queue, make("a.log")).await;

    let entry = queue.next_ready(now()).unwrap();
    assert_eq!(entry.attempts, 0);
    assert_eq!(entry.next_attempt_at, None);
}

pub async fn capacity_rejects_duplicate_job<J: QueueJob>(make: fn(&str) -> J) {
    let mut queue = FileQueue::<J>::new(1);
    enqueue(&mut queue, make("a.log")).await;

    assert!(queue.enqueue(make("a.log")).await.is_err());

    assert_eq!(drain(&mut queue).await, jobs(make, &["a.log"]));
}

pub async fn rejects_with_queue_full_err<J: QueueJob>(make: fn(&str) -> J) {
    let mut queue = FileQueue::<J>::new(1);
    enqueue(&mut queue, make("a.log")).await;

    let rejected = make("b.log");
    let rejected_name = rejected.name();
    let EnqueueErr::QueueFullErr(err) = queue.enqueue(rejected).await.unwrap_err() else {
        panic!("expected QueueFullErr");
    };
    assert_eq!(err.label, J::LABEL);
    assert_eq!(err.capacity, 1);
    assert_eq!(err.name, rejected_name);
    assert_eq!(
        err.to_string(),
        format!(
            "{} queue is full (capacity 1); rejected job for file {}",
            J::LABEL,
            rejected_name
        )
    );
}

pub async fn rejection_does_not_persist<J: QueueJob>(tmp: &str, make: fn(&str) -> J) {
    let (_dir, path) = temp_path(tmp);

    {
        let mut queue = FileQueue::<J>::from_snapshot(
            1,
            open::<J>(&path).await,
            Persistence::BestEffort,
        );
        enqueue(&mut queue, make("a.log")).await;
        assert!(queue.enqueue(make("b.log")).await.is_err());
        assert_eq!(queue.len(), 1);
    }

    assert_eq!(on_disk::<J>(&path).await, jobs(make, &["a.log"]));
}

pub async fn persist_failure_is_swallowed<J: QueueJob>(tmp: &str, make: fn(&str) -> J) {
    let (_dir, path) = temp_path(tmp);
    let mut queue = FileQueue::<J>::from_snapshot(
        DEFAULT_CAPACITY,
        open::<J>(&path).await,
        Persistence::BestEffort,
    );

    test_files::block_with_dir(&path).await;

    enqueue(&mut queue, make("a.log")).await;
    assert_eq!(queue.len(), 1);
}
