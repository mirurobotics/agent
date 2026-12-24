// internal crates
use super::*;

pub mod ack {
    use super::*;

    pub async fn persist_failure_still_acks<J: QueueJob>(tmp: &str, make: fn(&str) -> J) {
        let TempPath { _dir, path } = temp_path(tmp);
        let mut queue = FileQueue::<J>::from_snapshot(
            DEFAULT_CAPACITY,
            open::<J>(&path).await,
            Persistence::Durable,
        );
        enqueue(&mut queue, make("a.log")).await;
        let id = queue.next_ready(now()).unwrap().id;

        test_files::block_with_dir(&path).await;

        assert!(queue.ack(id).await.is_some());
        assert!(queue.is_empty());
    }

    pub async fn unknown_id_is_ignored<J: QueueJob>(make: fn(&str) -> J) {
        let mut queue = FileQueue::<J>::new(DEFAULT_CAPACITY);
        enqueue(&mut queue, make("a.log")).await;

        assert!(queue.ack(Uuid::new_v4()).await.is_none());
        assert_eq!(queue.len(), 1);
    }

    pub async fn one_duplicate_leaves_the_other<J: QueueJob>(make: fn(&str) -> J) {
        let mut queue = FileQueue::<J>::new(DEFAULT_CAPACITY);
        let job = make("a.log");
        enqueue(&mut queue, job.clone()).await;
        enqueue(&mut queue, job).await;

        let entry = queue.next_ready(now()).unwrap();
        queue.ack(entry.id).await.unwrap();

        assert_eq!(queue.len(), 1);
        assert_ne!(queue.next_ready(now()).unwrap().id, entry.id);
    }
}

pub mod update_job {
    use super::*;

    pub async fn replaces_the_job_in_place<J: QueueJob>(make: fn(&str) -> J) {
        let mut queue = FileQueue::<J>::new(4);
        enqueue(&mut queue, make("a.log")).await;
        enqueue(&mut queue, make("b.log")).await;

        let entry = queue.next_ready(now()).unwrap();
        queue
            .update_job(entry.id, |job| *job = make("c.log"))
            .await
            .unwrap();

        assert_eq!(queue.len(), 2);
        assert_eq!(queue.next_ready(now()).unwrap().id, entry.id);
        assert_eq!(drain(&mut queue).await, jobs(make, &["c.log", "b.log"]));
    }

    pub async fn unknown_id_errs<J: QueueJob>(make: fn(&str) -> J) {
        let mut queue = FileQueue::<J>::new(4);
        enqueue(&mut queue, make("a.log")).await;
        let id = Uuid::new_v4();

        let err = queue
            .update_job(id, |job| *job = make("b.log"))
            .await
            .unwrap_err();

        assert_eq!(err.id, id);
        assert_eq!(drain(&mut queue).await, jobs(make, &["a.log"]));
    }

    pub async fn persists<J: QueueJob>(tmp: &str, make: fn(&str) -> J) {
        let TempPath { _dir, path } = temp_path(tmp);
        let mut queue = FileQueue::<J>::from_snapshot(
            DEFAULT_CAPACITY,
            open::<J>(&path).await,
            Persistence::BestEffort,
        );
        enqueue(&mut queue, make("a.log")).await;

        let entry = queue.next_ready(now()).unwrap();
        queue
            .update_job(entry.id, |job| *job = make("b.log"))
            .await
            .unwrap();

        assert_eq!(on_disk::<J>(&path).await, jobs(make, &["b.log"]));
    }
}

pub mod retry {
    use super::*;

    pub async fn rotates_to_the_tail<J: QueueJob>(make: fn(&str) -> J) {
        let mut queue = FileQueue::<J>::new(2);
        enqueue(&mut queue, make("a.log")).await;
        enqueue(&mut queue, make("b.log")).await;

        let entry = queue.next_ready(now()).unwrap();
        assert!(queue.retry(entry.id, entry.attempts, now()).await);
        assert_eq!(queue.len(), 2);

        assert_eq!(drain(&mut queue).await, jobs(make, &["b.log", "a.log"]));
    }

    pub async fn is_not_capacity_gated<J: QueueJob>(make: fn(&str) -> J) {
        let mut queue = FileQueue::<J>::new(1);
        enqueue(&mut queue, make("a.log")).await;

        let entry = queue.next_ready(now()).unwrap();
        assert!(queue.retry(entry.id, 2, now()).await);

        assert_eq!(queue.len(), 1);
        let entry = queue.next_ready(now()).unwrap();
        assert_eq!(entry.job, make("a.log"));
        assert_eq!(entry.attempts, 2);
    }

    pub async fn unknown_id_is_ignored<J: QueueJob>(make: fn(&str) -> J) {
        let mut queue = FileQueue::<J>::new(DEFAULT_CAPACITY);
        enqueue(&mut queue, make("a.log")).await;

        assert!(!queue.retry(Uuid::new_v4(), 1, now()).await);

        assert_eq!(queue.len(), 1);
        let entry = queue.next_ready(now()).unwrap();
        assert_eq!(entry.attempts, 0);
        assert_eq!(entry.next_attempt_at, None);
    }

    pub async fn order_survives_a_reload<J: QueueJob>(tmp: &str, make: fn(&str) -> J) {
        let TempPath { _dir, path } = temp_path(tmp);
        let id;

        {
            let mut queue = FileQueue::<J>::from_snapshot(
                DEFAULT_CAPACITY,
                open::<J>(&path).await,
                Persistence::BestEffort,
            );
            enqueue(&mut queue, make("a.log")).await;
            enqueue(&mut queue, make("b.log")).await;
            let entry = queue.next_ready(now()).unwrap();
            id = entry.id;
            assert!(queue.retry(entry.id, entry.attempts, now()).await);
        }

        let reloaded = FileQueue::<J>::from_snapshot(
            DEFAULT_CAPACITY,
            open::<J>(&path).await,
            Persistence::BestEffort,
        );
        assert_eq!(on_disk::<J>(&path).await, jobs(make, &["b.log", "a.log"]));
        assert_ne!(reloaded.next_ready(now()).unwrap().id, id);
    }

    pub async fn attempt_state_survives_reload<J: QueueJob>(tmp: &str, make: fn(&str) -> J) {
        let TempPath { _dir, path } = temp_path(tmp);
        let deadline = now() + TimeDelta::hours(1);

        {
            let mut queue = FileQueue::<J>::from_snapshot(
                DEFAULT_CAPACITY,
                open::<J>(&path).await,
                Persistence::BestEffort,
            );
            enqueue(&mut queue, make("a.log")).await;
            let entry = queue.next_ready(now()).unwrap();
            assert!(queue.retry(entry.id, 5, deadline).await);
            assert_eq!(queue.len(), 1);
        }

        let reloaded = FileQueue::<J>::from_snapshot(
            DEFAULT_CAPACITY,
            open::<J>(&path).await,
            Persistence::BestEffort,
        );
        assert!(reloaded.next_ready(now()).is_none());
        let entry = reloaded.next_ready(deadline).unwrap();
        assert_eq!(entry.attempts, 5);
        assert_eq!(entry.next_attempt_at, Some(deadline));
    }
}
