// internal crates
use super::*;

pub async fn persists_under_the_returned_id<J: QueueJob>(tmp: &str, make: fn(&str) -> J) {
    let (_dir, path) = temp_path(tmp);

    let id = {
        let mut queue = durable_queue::<J>(&path).await;
        let id = queue.enqueue(make("a.log")).await.unwrap();
        assert_eq!(queue.next_ready(now()).unwrap().id, id);
        id
    };

    let reloaded = durable_queue::<J>(&path).await;
    let entry = reloaded.next_ready(now()).unwrap();
    assert_eq!(entry.id, id);
    assert_eq!(entry.job, make("a.log"));
}

pub async fn persist_failure_rolls_back<J: QueueJob>(tmp: &str, make: fn(&str) -> J) {
    let (_dir, path) = temp_path(tmp);
    let mut queue = durable_queue::<J>(&path).await;
    enqueue(&mut queue, make("a.log")).await;

    test_files::block_with_dir(&path).await;

    let err = queue.enqueue(make("b.log")).await.unwrap_err();
    assert!(matches!(err, EnqueueErr::FileSysErr(_)), "{err:?}");
    assert_eq!(queued(&queue), jobs(make, &["a.log"]));
}

async fn durable_queue<J: QueueJob>(path: &File) -> FileQueue<J> {
    FileQueue::<J>::from_snapshot(
        DEFAULT_CAPACITY,
        open::<J>(path).await,
        Persistence::Durable,
    )
}
