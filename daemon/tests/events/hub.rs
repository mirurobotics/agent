// internal crates
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::events::hub::{EventHub, SpawnOptions};
use miru_daemon::events::model::{EventArgs, DEPLOYMENT_DEPLOYED};

// external crates
use chrono::Utc;

struct Fixture {
    dir: test_dirs::TempDir,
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
    Fixture { dir, hub }
}

// ========================= PUBLISH ========================= //
mod publish {
    use super::*;
    use miru_daemon::events::errors::EventsErr;

    #[tokio::test]
    async fn returns_event_with_monotonic_ids() {
        let fixture = make_hub("hub_publish_mono").await;

        let event1 = fixture.hub.publish(make_event("test.a")).await.unwrap();
        let event2 = fixture.hub.publish(make_event("test.b")).await.unwrap();
        let event3 = fixture.hub.publish(make_event("test.c")).await.unwrap();

        assert_eq!(event1.id, 1);
        assert_eq!(event2.id, 2);
        assert_eq!(event3.id, 3);
    }

    #[tokio::test]
    async fn preserves_event_type() {
        let fixture = make_hub("hub_publish_type").await;

        let env = fixture
            .hub
            .publish(make_event(DEPLOYMENT_DEPLOYED))
            .await
            .unwrap();
        assert_eq!(env.event_type, DEPLOYMENT_DEPLOYED);
    }

    #[tokio::test]
    async fn try_publish_does_not_panic_on_success() {
        let fixture = make_hub("hub_try_publish").await;
        fixture.hub.try_publish(make_event("test.ok")).await;
    }

    #[tokio::test]
    async fn publish_after_shutdown_returns_error() {
        let fixture = make_hub("hub_pub_shutdown").await;
        let log_file = fixture.dir.file("events.jsonl");
        let hub_actor = EventHub::spawn(log_file, SpawnOptions::default())
            .await
            .unwrap();

        hub_actor.handle.shutdown().await.unwrap();
        hub_actor.worker_task.await.unwrap();

        let result = hub_actor.handle.publish(make_event("too.late")).await;
        assert!(
            matches!(result, Err(EventsErr::SendActorMessageErr(_))),
            "publish after shutdown should return SendActorMessageErr, got: {result:?}"
        );
    }

    #[tokio::test]
    async fn try_publish_after_shutdown_does_not_panic() {
        let fixture = make_hub("hub_try_pub_shutdown").await;
        let log_file = fixture.dir.file("events.jsonl");
        let hub_actor = EventHub::spawn(log_file, SpawnOptions::default())
            .await
            .unwrap();

        hub_actor.handle.shutdown().await.unwrap();
        hub_actor.worker_task.await.unwrap();

        hub_actor.handle.try_publish(make_event("too.late")).await;
    }
}

// ========================= REPLAY ========================= //
mod replay {
    use super::*;

    #[tokio::test]
    async fn replays_all_from_zero() {
        let fixture = make_hub("hub_replay_zero").await;

        fixture.hub.publish(make_event("a")).await.unwrap();
        fixture.hub.publish(make_event("b")).await.unwrap();

        let events = fixture.hub.replay_after(0).await.unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].id, 1);
        assert_eq!(events[1].id, 2);
    }

    #[tokio::test]
    async fn replays_after_cursor() {
        let fixture = make_hub("hub_replay_cursor").await;

        fixture.hub.publish(make_event("a")).await.unwrap();
        fixture.hub.publish(make_event("b")).await.unwrap();
        fixture.hub.publish(make_event("c")).await.unwrap();

        let events = fixture.hub.replay_after(1).await.unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].id, 2);
        assert_eq!(events[1].id, 3);
    }

    #[tokio::test]
    async fn replays_empty_when_cursor_at_latest() {
        let fixture = make_hub("hub_replay_empty").await;

        fixture.hub.publish(make_event("a")).await.unwrap();

        let events = fixture.hub.replay_after(1).await.unwrap();
        assert!(events.is_empty());
    }
}

// ========================= SUBSCRIBE ========================= //
mod subscribe {
    use super::*;

    #[tokio::test]
    async fn receives_live_events() {
        let fixture = make_hub("hub_sub_live").await;
        let mut rx = fixture.hub.subscribe();

        let published = fixture.hub.publish(make_event("live.event")).await.unwrap();
        let received = rx.recv().await.unwrap();

        assert_eq!(received.id, published.id);
        assert_eq!(received.event_type, "live.event");
    }

    #[tokio::test]
    async fn receives_multiple_events_in_order() {
        let fixture = make_hub("hub_sub_order").await;
        let mut rx = fixture.hub.subscribe();

        fixture.hub.publish(make_event("first")).await.unwrap();
        fixture.hub.publish(make_event("second")).await.unwrap();

        let event1 = rx.recv().await.unwrap();
        let event2 = rx.recv().await.unwrap();

        assert_eq!(event1.event_type, "first");
        assert_eq!(event2.event_type, "second");
        assert!(event2.id > event1.id);
    }

    #[tokio::test]
    async fn multiple_subscribers_receive_same_event() {
        let fixture = make_hub("hub_sub_multi").await;
        let mut rx1 = fixture.hub.subscribe();
        let mut rx2 = fixture.hub.subscribe();

        let published = fixture.hub.publish(make_event("shared")).await.unwrap();

        let event1 = rx1.recv().await.unwrap();
        let event2 = rx2.recv().await.unwrap();

        assert_eq!(event1.id, published.id);
        assert_eq!(event2.id, published.id);
        assert_eq!(event1.event_type, "shared");
        assert_eq!(event2.event_type, "shared");
    }

    #[tokio::test]
    async fn subscriber_before_any_events_receives_first_live() {
        let fixture = make_hub("hub_sub_fresh").await;
        let mut rx = fixture.hub.subscribe();

        let published = fixture.hub.publish(make_event("first.ever")).await.unwrap();
        let received = rx.recv().await.unwrap();

        assert_eq!(received.id, published.id);
        assert_eq!(received.event_type, "first.ever");
    }
}

// ========================= SHUTDOWN ========================= //
mod shutdown {
    use super::*;
    use miru_daemon::events::errors::EventsErr;

    #[tokio::test]
    async fn shutdown_completes_without_error() {
        let fixture = make_hub("hub_shutdown").await;
        fixture
            .hub
            .publish(make_event("before_shutdown"))
            .await
            .unwrap();
        fixture.hub.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn publish_after_shutdown_returns_error() {
        let fixture = make_hub("hub_pub_after_shutdown").await;
        let log_file = fixture.dir.file("events.jsonl");
        let hub_actor = EventHub::spawn(log_file, SpawnOptions::default())
            .await
            .unwrap();

        hub_actor.handle.shutdown().await.unwrap();
        hub_actor.worker_task.await.unwrap();

        let result = hub_actor.handle.publish(make_event("too.late")).await;
        assert!(
            matches!(result, Err(EventsErr::SendActorMessageErr(_))),
            "publish after shutdown should return SendActorMessageErr, got: {result:?}"
        );
    }

    #[tokio::test]
    async fn publish_pending_at_shutdown_returns_receive_error() {
        let fixture = make_hub("hub_pending_at_shutdown").await;

        let (stopped, published) = tokio::join!(
            fixture.hub.shutdown(),
            fixture.hub.publish(make_event("too.late")),
        );

        stopped.unwrap();
        assert!(matches!(
            published,
            Err(EventsErr::ReceiveActorMessageErr(_))
        ));
    }
}

// ========================= PERSISTENCE ========================= //
mod persistence {
    use super::*;

    #[tokio::test]
    async fn events_survive_hub_restart() {
        let dir = test_dirs::temp("hub_persist").unwrap();
        let log_file = dir.file("events.jsonl");

        {
            let hub_actor = EventHub::spawn(log_file.clone(), SpawnOptions::default())
                .await
                .unwrap();
            hub_actor.handle.publish(make_event("first")).await.unwrap();
            hub_actor
                .handle
                .publish(make_event("second"))
                .await
                .unwrap();
            hub_actor.handle.shutdown().await.unwrap();
            hub_actor.worker_task.await.unwrap();
        }

        {
            let hub = EventHub::spawn(log_file, SpawnOptions::default())
                .await
                .unwrap()
                .handle;
            let events = hub.replay_after(0).await.unwrap();
            assert_eq!(events.len(), 2);
            assert_eq!(events[0].event_type, "first");
            assert_eq!(events[1].event_type, "second");

            let event3 = hub.publish(make_event("third")).await.unwrap();
            assert_eq!(event3.id, 3);
        }
    }
}
