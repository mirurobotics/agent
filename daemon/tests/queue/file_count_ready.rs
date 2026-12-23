// internal crates
use super::*;

pub async fn counts_only_ready_entries<J: QueueJob>(make: fn(&str) -> J) {
    let mut queue = FileQueue::<J>::new(DEFAULT_CAPACITY);
    assert_eq!(queue.count_ready(now()), 0);

    enqueue(&mut queue, make("a.log")).await;
    enqueue(&mut queue, make("b.log")).await;
    enqueue_waiting(&mut queue, make("waiting"), 1, now() + TimeDelta::hours(1)).await;

    assert_eq!(queue.count_ready(now()), 2);
    assert_eq!(queue.len(), 3);
}
