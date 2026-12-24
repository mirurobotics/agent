// internal crates
use super::*;

/// Selection: which entry is eligible, and what selection does *not* do.
pub mod next_ready {
    use super::*;

    pub async fn skips_waiting_entries<J: QueueJob>(make: fn(&str) -> J) {
        let mut queue = FileQueue::<J>::new(DEFAULT_CAPACITY);
        let deadline = now() + TimeDelta::hours(1);
        enqueue_waiting(&mut queue, make("waiting"), 1, deadline).await;
        enqueue(&mut queue, make("ready_1")).await;
        enqueue(&mut queue, make("ready_2")).await;

        assert_eq!(drain(&mut queue).await, jobs(make, &["ready_1", "ready_2"]));

        assert!(queue.next_ready(now()).is_none());
        assert_eq!(
            queue.next_ready(deadline).unwrap().job,
            make("waiting"),
            "an entry should be ready at exactly its deadline"
        );
    }

    pub async fn is_none_when_empty<J: QueueJob>(_make: fn(&str) -> J) {
        let queue = FileQueue::<J>::new(DEFAULT_CAPACITY);
        assert!(queue.next_ready(now()).is_none());
    }

    pub async fn keeps_entry_on_disk_until_ack<J: QueueJob>(tmp: &str, make: fn(&str) -> J) {
        let TempPath { _dir, path } = temp_path(tmp);
        let mut queue = FileQueue::<J>::from_snapshot(
            DEFAULT_CAPACITY,
            open::<J>(&path).await,
            Persistence::BestEffort,
        );
        enqueue(&mut queue, make("a.log")).await;
        enqueue(&mut queue, make("b.log")).await;

        let entry = queue.next_ready(now()).unwrap();
        assert_eq!(on_disk::<J>(&path).await, jobs(make, &["a.log", "b.log"]));

        let acked = queue.ack(entry.id).await.unwrap();
        assert_eq!(acked.id, entry.id);
        assert_eq!(on_disk::<J>(&path).await, jobs(make, &["b.log"]));
    }
}

pub mod count_ready {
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
}

pub mod next_attempt {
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
}

pub mod reset_invalid_deadlines {
    use super::*;

    pub async fn pulls_back_only_past_horizon<J: QueueJob>(make: fn(&str) -> J) {
        let mut queue = FileQueue::<J>::new(DEFAULT_CAPACITY);
        let horizon = now() + TimeDelta::hours(24);
        let inside = horizon - TimeDelta::seconds(1);
        let beyond = horizon + TimeDelta::seconds(1);
        for (name, deadline) in [("a.log", inside), ("b.log", horizon), ("c.log", beyond)] {
            enqueue_waiting(&mut queue, make(name), 1, deadline).await;
        }

        queue.reset_invalid_deadlines(horizon).await;

        let mut drained = Vec::new();
        while let Some(entry) = queue.next_ready(beyond) {
            drained.push((entry.job, entry.next_attempt_at));
            queue.ack(entry.id).await;
        }
        assert_eq!(
            drained,
            vec![
                (make("a.log"), Some(inside)),
                (make("b.log"), Some(horizon)),
                (make("c.log"), Some(horizon)),
            ]
        );
    }

    pub async fn is_a_noop_when_all_inside<J: QueueJob>(make: fn(&str) -> J) {
        let mut queue = FileQueue::<J>::new(DEFAULT_CAPACITY);
        let horizon = now() + TimeDelta::hours(24);
        enqueue(&mut queue, make("a.log")).await;

        queue.reset_invalid_deadlines(horizon).await;

        assert_eq!(queue.next_ready(now()).unwrap().next_attempt_at, None);
    }

    pub async fn persists<J: QueueJob>(tmp: &str, make: fn(&str) -> J) {
        let TempPath { _dir, path } = temp_path(tmp);
        let horizon = now() + TimeDelta::hours(24);
        let beyond = horizon + TimeDelta::seconds(1);

        {
            let mut queue = FileQueue::<J>::from_snapshot(
                DEFAULT_CAPACITY,
                open::<J>(&path).await,
                Persistence::BestEffort,
            );
            enqueue_waiting(&mut queue, make("a.log"), 1, beyond).await;
            queue.reset_invalid_deadlines(horizon).await;
        }

        let reloaded = FileQueue::<J>::from_snapshot(
            DEFAULT_CAPACITY,
            open::<J>(&path).await,
            Persistence::BestEffort,
        );
        let entry = reloaded.next_ready(horizon).unwrap();
        assert_eq!(entry.next_attempt_at, Some(horizon));
    }
}

pub mod earliest_next_attempt {
    use super::*;

    pub async fn returns_the_minimum<J: QueueJob>(make: fn(&str) -> J) {
        let mut queue = FileQueue::<J>::new(DEFAULT_CAPACITY);
        assert_eq!(queue.earliest_next_attempt(), None);

        let earlier = now() + TimeDelta::hours(1);
        let later = now() + TimeDelta::hours(2);
        for (name, deadline) in [("a.log", later), ("b.log", earlier)] {
            enqueue_waiting(&mut queue, make(name), 1, deadline).await;
        }
        assert_eq!(queue.earliest_next_attempt(), Some(earlier));

        enqueue(&mut queue, make("c.log")).await;
        assert_eq!(
            queue.earliest_next_attempt(),
            Some(DateTime::<Utc>::MIN_UTC),
            "an entry with no deadline should count as MIN_UTC"
        );
    }
}
