// internal crates
use super::*;

pub async fn empty_loads_empty_queue<J: QueueJob>(tmp: &str, _make: fn(&str) -> J) {
    let TempPath { _dir, path } = temp_path(tmp);

    let queue = FileQueue::<J>::from_snapshot(8, open::<J>(&path).await, Persistence::BestEffort);

    assert!(queue.is_empty());
    assert_eq!(queue.len(), 0);
}

pub async fn loads_an_over_capacity_backlog<J: QueueJob>(tmp: &str, make: fn(&str) -> J) {
    let TempPath { _dir, path } = temp_path(tmp);

    {
        let mut queue = FileQueue::<J>::from_snapshot(
            DEFAULT_CAPACITY,
            open::<J>(&path).await,
            Persistence::BestEffort,
        );
        for name in ["a.log", "b.log", "c.log"] {
            enqueue(&mut queue, make(name)).await;
        }
    }

    let mut queue =
        FileQueue::<J>::from_snapshot(2, open::<J>(&path).await, Persistence::BestEffort);
    assert_eq!(queue.len(), 3);
    assert!(queue.enqueue(make("d.log")).await.is_err());

    assert_eq!(
        drain(&mut queue).await,
        jobs(make, &["a.log", "b.log", "c.log"])
    );
}

pub async fn missing_optionals_default<J: QueueJob>(tmp: &str, make: fn(&str) -> J) {
    let TempPath { _dir, path } = temp_path(tmp);
    let snapshot = QueueSnapshot {
        entries: vec![QueueEntry {
            id: Uuid::new_v4(),
            job: make("a.log"),
            attempts: 7,
            next_attempt_at: Some(now()),
        }],
    };
    let mut value = serde_json::to_value(&snapshot).unwrap();
    for entry in value["entries"].as_array_mut().unwrap() {
        let entry = entry.as_object_mut().unwrap();
        entry.remove("id");
        entry.remove("attempts");
        entry.remove("next_attempt_at");
    }
    files::write_string(&path, &value.to_string(), WriteOptions::OVERWRITE_ATOMIC)
        .await
        .unwrap();

    let mut queue =
        FileQueue::<J>::from_snapshot(8, open::<J>(&path).await, Persistence::BestEffort);
    assert_eq!(queue.len(), 1);
    let entry = queue.next_ready(now()).unwrap();
    assert_eq!(entry.attempts, 0);
    assert_eq!(entry.next_attempt_at, None);
    assert!(queue.ack(entry.id).await.is_some());
    assert!(queue.is_empty());
}
