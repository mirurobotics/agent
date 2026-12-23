// internal crates
use crate::sync::syncer::tests::*;

pub mod state {
    use super::*;

    #[test]
    fn default_values() {
        let state = State::default();
        let expected = State {
            last_attempted_sync_at: DateTime::<Utc>::UNIX_EPOCH,
            last_synced_at: DateTime::<Utc>::UNIX_EPOCH,
            cooldown_ends_at: DateTime::<Utc>::UNIX_EPOCH,
            err_streak: 0,
        };
        assert_eq!(state, expected);
    }

    #[tokio::test]
    async fn is_in_cooldown() {
        let state = State {
            last_attempted_sync_at: Utc::now(),
            last_synced_at: Utc::now(),
            cooldown_ends_at: Utc::now() + TimeDelta::seconds(10),
            err_streak: 0,
        };
        assert!(state.is_in_cooldown());

        let state = State {
            last_attempted_sync_at: Utc::now(),
            last_synced_at: Utc::now(),
            cooldown_ends_at: Utc::now() - TimeDelta::seconds(10),
            err_streak: 0,
        };
        assert!(!state.is_in_cooldown());
    }
}

pub mod is_in_cooldown {
    use super::*;

    #[tokio::test]
    async fn true_when_in_cooldown() {
        let fixture = Fixture::new("syncer_ext_cooldown_true").await;

        fixture
            .syncer
            .set_sync_state(State {
                cooldown_ends_at: Utc::now() + TimeDelta::seconds(60),
                ..State::default()
            })
            .await
            .unwrap();

        assert!(fixture.syncer.is_in_cooldown().await.unwrap());
    }

    #[tokio::test]
    async fn false_when_not_in_cooldown() {
        let fixture = Fixture::new("syncer_ext_cooldown_false").await;
        assert!(!fixture.syncer.is_in_cooldown().await.unwrap());
    }
}

pub mod get_cooldown_ends_at {
    use super::*;

    #[tokio::test]
    async fn get_cooldown_ends_at() {
        let fixture = Fixture::new("syncer_ext_cooldown_ends").await;
        let target = Utc::now() + TimeDelta::seconds(120);

        fixture
            .syncer
            .set_sync_state(State {
                cooldown_ends_at: target,
                ..State::default()
            })
            .await
            .unwrap();

        assert_eq!(fixture.syncer.get_cooldown_ends_at().await.unwrap(), target);
    }
}

pub mod get_last_attempted_sync_at {
    use super::*;

    #[tokio::test]
    async fn get_last_attempted_sync_at() {
        let fixture = Fixture::new("syncer_ext_last_attempted").await;

        let before = Utc::now();
        fixture.syncer.sync().await.unwrap();
        let after = Utc::now();

        let attempted_at = fixture.syncer.get_last_attempted_sync_at().await.unwrap();
        assert!(attempted_at > before);
        assert!(attempted_at < after);
    }
}

pub mod system_metadata {
    use super::*;
    use miru_daemon::disk::system_metadata as cache;
    use miru_daemon::models;

    #[tokio::test]
    async fn reported_after_successful_sync() {
        let fixture = Fixture::new("sync_system_metadata_reported").await;

        fixture.syncer.sync().await.unwrap();

        assert_eq!(fixture.http_client.call_count(Call::UpdateDevice), 1);
        let cached = cache::read(&fixture.sys_metadata_cache).await.unwrap();
        assert_eq!(cached, Some(models::system_metadata()));
    }

    #[tokio::test]
    async fn not_reported_again_when_unchanged() {
        let fixture = Fixture::new("sync_system_metadata_unchanged").await;

        fixture.syncer.sync().await.unwrap();
        fixture.reset_cooldown().await;
        fixture.syncer.sync().await.unwrap();

        assert_eq!(fixture.http_client.call_count(Call::UpdateDevice), 1);
    }

    #[tokio::test]
    async fn skipped_when_backend_unreachable() {
        let fixture = Fixture::new("sync_system_metadata_unreachable").await;
        fixture
            .http_client
            .set_list_all_deployments(|| Err(network_err()));

        fixture.syncer.sync().await.unwrap_err();

        assert_eq!(fixture.http_client.call_count(Call::UpdateDevice), 0);
        let cached = cache::read(&fixture.sys_metadata_cache).await.unwrap();
        assert_eq!(cached, None);
    }

    #[tokio::test]
    async fn reported_after_non_network_sync_failure() {
        let fixture = Fixture::new("sync_system_metadata_non_network_failure").await;
        fixture
            .http_client
            .set_list_all_deployments(|| Err(app_err()));

        fixture.syncer.sync().await.unwrap_err();

        assert_eq!(fixture.http_client.call_count(Call::UpdateDevice), 1);
        let cached = cache::read(&fixture.sys_metadata_cache).await.unwrap();
        assert_eq!(cached, Some(models::system_metadata()));
    }

    #[tokio::test]
    async fn failure_does_not_fail_sync() {
        let fixture = Fixture::new("sync_system_metadata_failure").await;
        fixture.http_client.set_update_device(|| Err(app_err()));

        fixture.assert_sync_succeeds().await;

        assert_eq!(fixture.http_client.call_count(Call::UpdateDevice), 1);
        let cached = cache::read(&fixture.sys_metadata_cache).await.unwrap();
        assert_eq!(cached, None);
    }
}

mod next_sync_event {
    use crate::sync::syncer::*;

    #[tokio::test]
    async fn returns_next_event() {
        let (tx, rx) = watch::channel(SyncEvent::SyncSuccess);
        let mut subscriber = Some(rx);
        tx.send(SyncEvent::CooldownEnd(CooldownEnd::SyncSuccess))
            .unwrap();

        assert!(matches!(
            next_sync_event(&mut subscriber).await,
            Some(SyncEvent::CooldownEnd(CooldownEnd::SyncSuccess))
        ));
    }

    #[tokio::test]
    async fn returns_none_when_stream_ends() {
        let (tx, rx) = watch::channel(SyncEvent::SyncSuccess);
        let mut subscriber = Some(rx);
        drop(tx);

        assert!(next_sync_event(&mut subscriber).await.is_none());
    }

    #[tokio::test]
    async fn missing_subscription_remains_pending() {
        let mut subscriber = None;

        assert!(tokio::time::timeout(
            std::time::Duration::from_millis(10),
            next_sync_event(&mut subscriber),
        )
        .await
        .is_err());
    }
}
