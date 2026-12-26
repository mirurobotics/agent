// internal crates
use super::*;

#[tokio::test]
async fn init_skips_an_event_with_no_id_after_it() {
    let dir = test_dirs::temp("ev_overflow_init").unwrap();
    write_log(&dir, &[i64::MAX, 5]).await;

    let mut store = make_store(&dir, DEFAULT_MAX_RETAINED).await;
    assert_eq!(vec![5], replayed_ids(&store));

    let event = store.append(make_event("test.next")).await.unwrap();
    assert_eq!(6, event.id);
}

#[tokio::test]
async fn a_failed_append_changes_nothing() {
    let dir = test_dirs::temp("ev_overflow_append").unwrap();
    let last_id = i64::MAX - 1;
    write_log(&dir, &[last_id]).await;
    let log_file = dir.file("events.jsonl");
    let log_before = files::read_string(&log_file).await.unwrap();

    let mut store = make_store(&dir, DEFAULT_MAX_RETAINED).await;
    let failed = store.append(make_event("test.next")).await;

    assert!(matches!(failed, Err(EventsErr::EventIdOverflowErr(_))));
    assert_eq!(vec![last_id], replayed_ids(&store));
    let log_after = files::read_string(&log_file).await.unwrap();
    assert_eq!(log_before, log_after);
}

async fn write_log(dir: &filesys::Dir, event_ids: &[i64]) {
    let mut content = String::new();
    for event_id in event_ids {
        let event = Event {
            id: *event_id,
            event_type: "test.loaded".to_string(),
            occurred_at: Utc::now(),
            data: serde_json::json!({}),
        };
        content.push_str(&serde_json::to_string(&event).unwrap());
        content.push('\n');
    }
    let log_file = dir.file("events.jsonl");
    files::write_string(&log_file, &content, WriteOptions::default())
        .await
        .unwrap();
}

fn replayed_ids(store: &EventStore) -> Vec<i64> {
    let events = store.replay_after(0).unwrap();
    events.iter().map(|event| event.id).collect()
}
