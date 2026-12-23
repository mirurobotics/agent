// internal crates
use super::*;

pub async fn is_empty_when_empty<J: QueueJob>(_make: fn(&str) -> J) {
    let mut queue = FileQueue::<J>::new(DEFAULT_CAPACITY);

    let next = queue.next_attempt(now(), horizon()).await;

    assert_eq!(next, NextAttempt::Empty);
}

pub async fn returns_the_ready_entry<J: QueueJob>(make: fn(&str) -> J) {
    let mut queue = FileQueue::<J>::new(DEFAULT_CAPACITY);
    enqueue_waiting(&mut queue, make("a.log"), 1, now() + TimeDelta::minutes(5)).await;
    enqueue(&mut queue, make("b.log")).await;

    let NextAttempt::Ready(entry) = queue.next_attempt(now(), horizon()).await else {
        panic!("expected a ready entry");
    };

    assert_eq!(entry.job, make("b.log"));
}

pub async fn waits_for_earliest_deadline<J: QueueJob>(make: fn(&str) -> J) {
    let mut queue = FileQueue::<J>::new(DEFAULT_CAPACITY);
    for (name, minutes) in [("a.log", 20), ("b.log", 5)] {
        let deadline = now() + TimeDelta::minutes(minutes);
        enqueue_waiting(&mut queue, make(name), 1, deadline).await;
    }

    let next = queue.next_attempt(now(), horizon()).await;

    assert_eq!(next, NextAttempt::Backoff(Duration::from_secs(5 * 60)));
}

pub async fn pulls_in_deadline_past_horizon<J: QueueJob>(make: fn(&str) -> J) {
    let mut queue = FileQueue::<J>::new(DEFAULT_CAPACITY);
    enqueue_waiting(&mut queue, make("a.log"), 1, now() + TimeDelta::days(2)).await;

    let next = queue.next_attempt(now(), horizon()).await;

    assert_eq!(next, NextAttempt::Backoff(Duration::from_secs(3600)));
    assert_eq!(queue.earliest_next_attempt(), Some(horizon()));
}

fn horizon() -> DateTime<Utc> {
    now() + TimeDelta::hours(1)
}
