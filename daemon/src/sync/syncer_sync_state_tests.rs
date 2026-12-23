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
