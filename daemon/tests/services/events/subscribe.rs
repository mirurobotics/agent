// standard crates
use std::collections::HashSet;
use std::time::Duration;

// internal crates
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::events::hub::{EventHub, SpawnOptions};
use miru_daemon::events::model::EventArgs;
use miru_daemon::services::events as events_svc;

// external crates
use chrono::Utc;
use tokio_stream::StreamExt;

struct Fixture {
    _dir: test_dirs::TempDir,
    hub: EventHub,
}

fn make_event(event_type: &str) -> EventArgs {
    EventArgs {
        event_type: event_type.to_string(),
        occurred_at: Utc::now(),
        data: serde_json::json!({"test": true}),
    }
}

async fn make_hub(name: &str) -> Fixture {
    let dir = test_dirs::temp(name).unwrap();
    let log_file = dir.file("events.jsonl");
    let hub = EventHub::spawn(log_file, SpawnOptions::default())
        .await
        .unwrap()
        .handle;
    Fixture { _dir: dir, hub }
}

async fn make_hub_w_retained(name: &str, max_retained: usize) -> Fixture {
    let dir = test_dirs::temp(name).unwrap();
    let log_file = dir.file("events.jsonl");
    let opts = SpawnOptions {
        max_retained,
        ..SpawnOptions::default()
    };
    let hub = EventHub::spawn(log_file, opts).await.unwrap().handle;
    Fixture { _dir: dir, hub }
}

async fn collect_n<S>(
    stream: &mut S,
    count: usize,
    timeout: Duration,
) -> Vec<miru_daemon::events::model::Event>
where
    S: tokio_stream::Stream<Item = miru_daemon::events::model::Event> + Unpin,
{
    let mut items = Vec::new();
    let deadline = tokio::time::Instant::now() + timeout;
    for _ in 0..count {
        match tokio::time::timeout_at(deadline, stream.next()).await {
            Ok(Some(event)) => items.push(event),
            _ => break,
        }
    }
    items
}

// ========================= REPLAY ========================= //
mod replay {
    use super::*;

    #[tokio::test]
    async fn cursor_zero_replays_all_events() {
        let Fixture { _dir, hub } = make_hub("svc_sub_replay_all").await;

        hub.publish(make_event("a")).await.unwrap();
        hub.publish(make_event("b")).await.unwrap();
        hub.publish(make_event("c")).await.unwrap();

        let mut stream = events_svc::subscribe(&hub, Some(0), None).await.unwrap();
        let items = collect_n(&mut stream, 3, Duration::from_millis(500)).await;

        assert_eq!(items.len(), 3);
        assert_eq!(items[0].id, 1);
        assert_eq!(items[1].id, 2);
        assert_eq!(items[2].id, 3);
    }

    #[tokio::test]
    async fn cursor_after_some_replays_remaining() {
        let Fixture { _dir, hub } = make_hub("svc_sub_replay_partial").await;

        hub.publish(make_event("a")).await.unwrap();
        hub.publish(make_event("b")).await.unwrap();
        hub.publish(make_event("c")).await.unwrap();

        let mut stream = events_svc::subscribe(&hub, Some(2), None).await.unwrap();
        let items = collect_n(&mut stream, 1, Duration::from_millis(500)).await;

        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, 3);
    }

    #[tokio::test]
    async fn cursor_none_skips_replay() {
        let Fixture { _dir, hub } = make_hub("svc_sub_no_replay").await;

        hub.publish(make_event("old")).await.unwrap();
        hub.publish(make_event("old")).await.unwrap();

        let mut stream = events_svc::subscribe(&hub, None, None).await.unwrap();

        let items = collect_n(&mut stream, 1, Duration::from_millis(200)).await;
        assert!(
            items.is_empty(),
            "cursor=None should not replay historical events"
        );
    }

    #[tokio::test]
    async fn expired_cursor_returns_error() {
        let Fixture { _dir, hub } = make_hub_w_retained("svc_sub_expired", 4).await;

        for i in 0..6 {
            hub.publish(make_event(&format!("evt-{i}"))).await.unwrap();
        }

        let result = events_svc::subscribe(&hub, Some(1), None).await;
        assert!(result.is_err(), "expired cursor should return error");
    }
}

// ========================= LIVE ========================= //
mod live {
    use super::*;

    #[tokio::test]
    async fn receives_live_events_after_subscribe() {
        let Fixture { _dir, hub } = make_hub("svc_sub_live").await;

        let mut stream = events_svc::subscribe(&hub, None, None).await.unwrap();

        hub.publish(make_event("live.a")).await.unwrap();
        hub.publish(make_event("live.b")).await.unwrap();

        let items = collect_n(&mut stream, 2, Duration::from_millis(500)).await;

        assert_eq!(items.len(), 2);
        assert_eq!(items[0].event_type, "live.a");
        assert_eq!(items[1].event_type, "live.b");
    }

    // The dedup filter needs a publish racing the replay, which a test can't trigger reliably.
    #[tokio::test]
    async fn replay_then_live_delivers_all_without_duplicates() {
        let Fixture { _dir, hub } = make_hub("svc_sub_dedup").await;

        hub.publish(make_event("a")).await.unwrap();
        hub.publish(make_event("b")).await.unwrap();
        hub.publish(make_event("c")).await.unwrap();

        let mut stream = events_svc::subscribe(&hub, Some(0), None).await.unwrap();

        hub.publish(make_event("d")).await.unwrap();

        let items = collect_n(&mut stream, 5, Duration::from_millis(500)).await;

        let ids: Vec<i64> = items.iter().map(|event| event.id).collect();
        assert_eq!(
            ids,
            vec![1, 2, 3, 4],
            "expected no duplicates, got: {ids:?}"
        );
    }

    #[tokio::test]
    async fn post_subscribe_publish_is_captured_by_live_stream() {
        let Fixture { _dir, hub } = make_hub("svc_sub_gap").await;

        hub.publish(make_event("a")).await.unwrap();
        hub.publish(make_event("b")).await.unwrap();

        let mut stream = events_svc::subscribe(&hub, Some(0), None).await.unwrap();

        hub.publish(make_event("c")).await.unwrap();

        let items = collect_n(&mut stream, 4, Duration::from_millis(500)).await;
        let ids: Vec<i64> = items.iter().map(|event| event.id).collect();
        assert_eq!(
            ids,
            vec![1, 2, 3],
            "expected replay + live event, got: {ids:?}"
        );
    }
}

// =========================== FILTER =========================== //
mod filter {
    use super::*;

    #[tokio::test]
    async fn filters_replay_events_by_type() {
        let Fixture { _dir, hub } = make_hub("svc_sub_filter_replay").await;

        hub.publish(make_event("type.a")).await.unwrap();
        hub.publish(make_event("type.b")).await.unwrap();
        hub.publish(make_event("type.a")).await.unwrap();

        let filter = Some(HashSet::from(["type.a".to_string()]));
        let mut stream = events_svc::subscribe(&hub, Some(0), filter).await.unwrap();

        let items = collect_n(&mut stream, 3, Duration::from_millis(500)).await;

        assert_eq!(items.len(), 2, "only type.a events should pass filter");
        assert!(items.iter().all(|event| event.event_type == "type.a"));
    }

    #[tokio::test]
    async fn filters_live_events_by_type() {
        let Fixture { _dir, hub } = make_hub("svc_sub_filter_live").await;

        let filter = Some(HashSet::from(["type.a".to_string()]));
        let mut stream = events_svc::subscribe(&hub, None, filter).await.unwrap();

        hub.publish(make_event("type.a")).await.unwrap();
        hub.publish(make_event("type.b")).await.unwrap();

        let items = collect_n(&mut stream, 2, Duration::from_millis(500)).await;

        assert_eq!(items.len(), 1, "only type.a should pass filter");
        assert_eq!(items[0].event_type, "type.a");
    }

    #[tokio::test]
    async fn no_filter_returns_all_types() {
        let Fixture { _dir, hub } = make_hub("svc_sub_no_filter").await;

        hub.publish(make_event("type.a")).await.unwrap();
        hub.publish(make_event("type.b")).await.unwrap();
        hub.publish(make_event("type.c")).await.unwrap();

        let mut stream = events_svc::subscribe(&hub, Some(0), None).await.unwrap();
        let items = collect_n(&mut stream, 3, Duration::from_millis(500)).await;

        assert_eq!(items.len(), 3, "no filter should return all events");
        let types: Vec<&str> = items
            .iter()
            .map(|event| event.event_type.as_str())
            .collect();
        assert_eq!(types, vec!["type.a", "type.b", "type.c"]);
    }
}

// ========================= ERROR ========================= //
mod error {
    use super::*;

    #[tokio::test]
    async fn broadcast_lag_terminates_stream() {
        let dir = test_dirs::temp("svc_sub_lag").unwrap();
        let log_file = dir.file("events.jsonl");
        let opts = SpawnOptions {
            broadcast_capacity: 2,
            ..SpawnOptions::default()
        };
        let hub = EventHub::spawn(log_file, opts).await.unwrap().handle;

        let mut stream = events_svc::subscribe(&hub, None, None).await.unwrap();

        for i in 0..10 {
            hub.publish(make_event(&format!("flood-{i}")))
                .await
                .unwrap();
        }

        let items = collect_n(&mut stream, 10, Duration::from_millis(500)).await;
        assert!(
            items.len() < 10,
            "stream should have terminated due to lag, got all {} events",
            items.len()
        );
    }
}
