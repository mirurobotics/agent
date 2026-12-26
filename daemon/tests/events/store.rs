// internal crates
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::events::errors::EventsErr;
use miru_daemon::events::model::{Event, EventArgs, DEPLOYMENT_DEPLOYED};
use miru_daemon::events::store::{EventStore, DEFAULT_MAX_RETAINED};
use miru_daemon::filesys::{self, files, PathExt, WriteOptions};

// external crates
use chrono::Utc;

fn make_event(event_type: &str) -> EventArgs {
    EventArgs {
        event_type: event_type.to_string(),
        occurred_at: Utc::now(),
        data: serde_json::json!({"test": true}),
    }
}

async fn make_store(dir: &filesys::Dir, max_retained: usize) -> EventStore {
    let log_file = dir.file("events.jsonl");
    EventStore::init(log_file, max_retained).await.unwrap()
}

// ========================= INIT ========================= //
mod init {
    use super::*;

    #[tokio::test]
    async fn empty_dir_starts_at_id_1() {
        let dir = test_dirs::temp("ev_init_empty").unwrap();
        let store = make_store(&dir, DEFAULT_MAX_RETAINED).await;
        assert_eq!(store.earliest_id(), None);
        assert_eq!(store.latest_id(), None);
    }

    #[tokio::test]
    async fn loads_existing_log() {
        let dir = test_dirs::temp("ev_init_load").unwrap();
        let log_file = dir.file("events.jsonl");

        let event1 = Event {
            id: 5,
            event_type: "test.a".to_string(),
            occurred_at: Utc::now(),
            data: serde_json::json!({}),
        };
        let event2 = Event {
            id: 10,
            event_type: "test.b".to_string(),
            occurred_at: Utc::now(),
            data: serde_json::json!({}),
        };

        let content = format!(
            "{}\n{}\n",
            serde_json::to_string(&event1).unwrap(),
            serde_json::to_string(&event2).unwrap(),
        );
        files::write_string(&log_file, &content, WriteOptions::default())
            .await
            .unwrap();

        let store = make_store(&dir, DEFAULT_MAX_RETAINED).await;
        assert_eq!(store.earliest_id(), Some(5));
        assert_eq!(store.latest_id(), Some(10));

        let mut store = store;
        let env = store.append(make_event("test.c")).await.unwrap();
        assert_eq!(env.id, 11);
    }

    #[tokio::test]
    async fn skips_malformed_lines() {
        let dir = test_dirs::temp("ev_init_malformed").unwrap();
        let log_file = dir.file("events.jsonl");

        let valid = Event {
            id: 3,
            event_type: "test.ok".to_string(),
            occurred_at: Utc::now(),
            data: serde_json::json!({}),
        };

        let content = format!(
            "not valid json\n\n{}\n{{\"broken\": true}}\n",
            serde_json::to_string(&valid).unwrap(),
        );
        files::write_string(&log_file, &content, WriteOptions::default())
            .await
            .unwrap();

        let store = make_store(&dir, DEFAULT_MAX_RETAINED).await;
        assert_eq!(store.earliest_id(), Some(3));
        assert_eq!(store.latest_id(), Some(3));
    }

    #[tokio::test]
    async fn all_malformed_lines_produces_empty_store() {
        let dir = test_dirs::temp("ev_all_malformed").unwrap();
        let log_file = dir.file("events.jsonl");

        files::write_string(
            &log_file,
            "not json at all\n{\"broken\": true}\nalso garbage\n",
            WriteOptions::default(),
        )
        .await
        .unwrap();

        let mut store = EventStore::init(log_file, DEFAULT_MAX_RETAINED)
            .await
            .unwrap();
        assert_eq!(store.earliest_id(), None);
        assert_eq!(store.latest_id(), None);

        let event = store.append(make_event("first")).await.unwrap();
        assert_eq!(
            event.id, 1,
            "next_event_id should start at 1 when all lines were malformed"
        );
    }
}

// ========================= APPEND ========================= //
mod append {
    use super::*;

    #[tokio::test]
    async fn starts_a_new_line_after_a_cut_off_log() {
        let dir = test_dirs::temp("ev_append_cut_off").unwrap();
        let log_file = dir.file("events.jsonl");
        write_cut_off_line(&log_file).await;

        let mut store = make_store(&dir, DEFAULT_MAX_RETAINED).await;
        let event = store.append(make_event("test.a")).await.unwrap();

        assert_eq!(reloaded_ids(&dir).await, vec![event.id]);
    }

    #[tokio::test]
    async fn starts_a_new_line_after_a_failed_append() {
        let dir = test_dirs::temp("ev_append_failed").unwrap();
        let log_file = dir.file("events.jsonl");
        let mut store = make_store(&dir, DEFAULT_MAX_RETAINED).await;

        std::fs::create_dir(log_file.path()).unwrap();
        let failed = store.append(make_event("test.a")).await;
        assert!(matches!(failed, Err(EventsErr::FileSysErr(_))));

        std::fs::remove_dir(log_file.path()).unwrap();
        write_cut_off_line(&log_file).await;
        let event = store.append(make_event("test.b")).await.unwrap();

        assert_eq!(reloaded_ids(&dir).await, vec![event.id]);
    }

    async fn write_cut_off_line(log_file: &filesys::File) {
        files::write_string(log_file, "{\"id\": 1, \"ty", WriteOptions::default())
            .await
            .unwrap();
    }

    async fn reloaded_ids(dir: &filesys::Dir) -> Vec<i64> {
        let store = make_store(dir, DEFAULT_MAX_RETAINED).await;
        let events = store.replay_after(0).unwrap();
        events.iter().map(|event| event.id).collect()
    }

    #[tokio::test]
    async fn assigns_monotonic_ids() {
        let dir = test_dirs::temp("ev_append_mono").unwrap();
        let mut store = make_store(&dir, DEFAULT_MAX_RETAINED).await;

        let event1 = store.append(make_event("test.a")).await.unwrap();
        let event2 = store.append(make_event("test.b")).await.unwrap();
        let event3 = store.append(make_event("test.c")).await.unwrap();

        assert_eq!(event1.id, 1);
        assert_eq!(event2.id, 2);
        assert_eq!(event3.id, 3);
    }

    #[tokio::test]
    async fn persists_to_disk() {
        let dir = test_dirs::temp("ev_append_disk").unwrap();
        let log_file = dir.file("events.jsonl");

        {
            let mut store = make_store(&dir, DEFAULT_MAX_RETAINED).await;
            store.append(make_event("test.a")).await.unwrap();
            store.append(make_event("test.b")).await.unwrap();
        }

        let store = EventStore::init(log_file, DEFAULT_MAX_RETAINED)
            .await
            .unwrap();
        assert_eq!(store.earliest_id(), Some(1));
        assert_eq!(store.latest_id(), Some(2));
    }

    #[tokio::test]
    async fn preserves_event_type_and_data() {
        let dir = test_dirs::temp("ev_append_data").unwrap();
        let mut store = make_store(&dir, DEFAULT_MAX_RETAINED).await;

        let event_args = EventArgs {
            event_type: DEPLOYMENT_DEPLOYED.to_string(),
            occurred_at: Utc::now(),
            data: serde_json::json!({"deployment_id": "dpl-1", "activity_status": "deployed"}),
        };

        let event = store.append(event_args).await.unwrap();
        assert_eq!(event.event_type, DEPLOYMENT_DEPLOYED);
        assert_eq!(event.data["deployment_id"], "dpl-1");
        assert_eq!(event.data["activity_status"], "deployed");
    }
}

#[path = "store_id_overflow.rs"]
mod id_overflow;

// ========================= REPLAY ========================= //
mod replay {
    use super::*;

    #[tokio::test]
    async fn cursor_zero_returns_all() {
        let dir = test_dirs::temp("ev_replay_zero").unwrap();
        let mut store = make_store(&dir, DEFAULT_MAX_RETAINED).await;

        store.append(make_event("a")).await.unwrap();
        store.append(make_event("b")).await.unwrap();
        store.append(make_event("c")).await.unwrap();

        let events = store.replay_after(0).unwrap();
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].id, 1);
        assert_eq!(events[2].id, 3);
    }

    #[tokio::test]
    async fn returns_events_after_cursor() {
        let dir = test_dirs::temp("ev_replay_after").unwrap();
        let mut store = make_store(&dir, DEFAULT_MAX_RETAINED).await;

        store.append(make_event("a")).await.unwrap();
        store.append(make_event("b")).await.unwrap();
        store.append(make_event("c")).await.unwrap();

        let events = store.replay_after(1).unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].id, 2);
        assert_eq!(events[1].id, 3);
    }

    #[tokio::test]
    async fn cursor_at_latest_returns_empty() {
        let dir = test_dirs::temp("ev_replay_latest").unwrap();
        let mut store = make_store(&dir, DEFAULT_MAX_RETAINED).await;

        store.append(make_event("a")).await.unwrap();
        store.append(make_event("b")).await.unwrap();

        let events = store.replay_after(2).unwrap();
        assert!(events.is_empty());
    }

    #[tokio::test]
    async fn cursor_beyond_latest_returns_empty() {
        let dir = test_dirs::temp("ev_replay_beyond").unwrap();
        let mut store = make_store(&dir, DEFAULT_MAX_RETAINED).await;

        store.append(make_event("a")).await.unwrap();

        let events = store.replay_after(999).unwrap();
        assert!(events.is_empty());
    }

    #[tokio::test]
    async fn cursor_zero_on_empty_store_returns_empty() {
        let dir = test_dirs::temp("ev_empty_replay").unwrap();
        let store = make_store(&dir, DEFAULT_MAX_RETAINED).await;

        let result = store.replay_after(0);
        assert!(
            result.is_ok(),
            "replay_after(0) on empty store should succeed"
        );
        assert!(
            result.unwrap().is_empty(),
            "empty store should return empty replay"
        );
    }

    #[tokio::test]
    async fn expired_cursor_returns_error() {
        let dir = test_dirs::temp("ev_replay_expired").unwrap();
        let mut store = make_store(&dir, 4).await;

        for i in 0..5 {
            store.append(make_event(&format!("evt-{i}"))).await.unwrap();
        }

        let earliest = store.earliest_id().unwrap();
        assert!(
            earliest > 1,
            "expected compaction to have removed early events"
        );

        let result = store.replay_after(1);
        assert!(
            matches!(result, Err(EventsErr::CursorExpiredErr(_))),
            "expected CursorExpiredErr, got: {result:?}"
        );
    }
}

// ========================= COMPACTION ========================= //
mod compaction {
    use super::*;

    #[tokio::test]
    async fn compacts_when_exceeding_max_retained() {
        let dir = test_dirs::temp("ev_compact").unwrap();
        let max_retained = 10;
        let mut store = make_store(&dir, max_retained).await;

        for i in 0..=max_retained {
            store.append(make_event(&format!("evt-{i}"))).await.unwrap();
        }

        let keep_count = (max_retained * 80) / 100;
        let expected_earliest = (max_retained + 1) - keep_count + 1;
        assert_eq!(store.earliest_id(), Some(expected_earliest as i64));
        assert_eq!(store.latest_id(), Some((max_retained + 1) as i64));
    }

    #[tokio::test]
    async fn compacted_log_survives_reload() {
        let dir = test_dirs::temp("ev_compact_reload").unwrap();
        let max_retained = 6;
        let mut store = make_store(&dir, max_retained).await;

        for i in 0..8 {
            store.append(make_event(&format!("evt-{i}"))).await.unwrap();
        }

        let earliest_before = store.earliest_id().unwrap();
        let latest_before = store.latest_id().unwrap();

        let log_file = dir.file("events.jsonl");
        let reloaded = EventStore::init(log_file, max_retained).await.unwrap();
        assert_eq!(reloaded.earliest_id(), Some(earliest_before));
        assert_eq!(reloaded.latest_id(), Some(latest_before));
    }

    #[tokio::test]
    async fn append_after_compaction_continues_ids() {
        let dir = test_dirs::temp("ev_compact_ids").unwrap();
        let mut store = make_store(&dir, 4).await;

        for i in 0..5 {
            store.append(make_event(&format!("evt-{i}"))).await.unwrap();
        }

        let event6 = store.append(make_event("after-compact")).await.unwrap();
        assert_eq!(
            event6.id, 6,
            "IDs should continue monotonically after compaction"
        );
    }
}
