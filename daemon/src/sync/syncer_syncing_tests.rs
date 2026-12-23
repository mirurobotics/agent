// internal crates
use crate::sync::syncer::tests::*;

pub mod sync_success {
    use super::*;

    #[tokio::test]
    async fn deployments() {
        let fixture = Fixture::new("sync_deployments").await;

        let backend_dep = backend_api::models::Deployment {
            id: "dpl_1".to_string(),
            config_instances: Some(vec![backend_api::models::ConfigInstance {
                id: "cfg_inst_1".to_string(),
                content: Some(Box::new(backend_api::models::InstanceContent {
                    data: "{\"key\": \"value\"}".to_string(),
                    ..Default::default()
                })),
                ..Default::default()
            }]),
            ..Default::default()
        };

        let backend_dep_cloned = backend_dep.clone();
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep_cloned.clone()]));

        fixture.assert_sync_succeeds().await;

        assert_deployment_stored(&fixture.storage.deployments, "dpl_1").await;
        assert_cfg_inst_stored(&fixture.storage.cfg_insts.index, "cfg_inst_1").await;
        let _content = read_content(&fixture.storage.cfg_insts.content, "cfg_inst_1").await;
    }

    #[tokio::test]
    async fn success_resets_err_streak() {
        let fixture = Fixture::new("sync_success_resets_streak").await;

        fixture
            .http_client
            .set_list_all_deployments(|| Err(app_err()));

        for _ in 0..3 {
            fixture.syncer.sync().await.unwrap_err();
            fixture.reset_cooldown().await;
        }

        let state = fixture.syncer.get_sync_state().await.unwrap();
        assert_eq!(state.err_streak, 3);

        fixture.http_client.set_list_all_deployments(|| Ok(vec![]));

        fixture.assert_sync_succeeds().await;
    }
}

pub mod sync_failure {
    use super::*;

    #[tokio::test]
    async fn in_cooldown_error() {
        let fixture = Fixture::new("sync_in_cooldown_error").await;

        fixture
            .syncer
            .set_sync_state(State {
                last_attempted_sync_at: DateTime::<Utc>::UNIX_EPOCH,
                last_synced_at: DateTime::<Utc>::UNIX_EPOCH,
                cooldown_ends_at: Utc::now() + TimeDelta::seconds(10),
                err_streak: 0,
            })
            .await
            .unwrap();

        let error = fixture.syncer.sync().await.unwrap_err();
        assert!(matches!(error, SyncErr::InCooldownErr(_)));
    }

    #[tokio::test]
    async fn token_manager_failure() {
        let fixture = Fixture::new("sync_token_mngr_failure").await;

        fixture.token_mngr.shutdown().await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;

        let error = fixture.syncer.sync().await.unwrap_err();

        assert!(matches!(error, SyncErr::AuthnErr(_)));

        let state = fixture.syncer.get_sync_state().await.unwrap();
        assert_eq!(state.err_streak, 1);

        assert_eq!(fixture.http_client.requests(), []);
    }

    #[tokio::test(start_paused = true)]
    async fn network_error() {
        let fixture = Fixture::new("sync_network_error").await;

        fixture.fail_requests(network_err);

        let base_cooldown = TimeDelta::seconds(fixture.backoff.base_secs);
        for _ in 0..10 {
            fixture.assert_sync_fails(true, base_cooldown, 0).await;
        }
    }

    #[tokio::test]
    async fn non_network_error() {
        let fixture = Fixture::new("sync_non_network_error").await;

        fixture
            .http_client
            .set_list_all_deployments(|| Err(app_err()));
        fixture
            .http_client
            .set_update_deployment(|| Err(network_err()));

        for i in 0..10 {
            let cooldown_secs = cooldown::calc(&fixture.backoff, i + 1);
            let cooldown_duration = TimeDelta::seconds(cooldown_secs);
            fixture
                .assert_sync_fails(false, cooldown_duration, i + 1)
                .await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn non_network_error_to_network_error_to_recovery() {
        let fixture = Fixture::new("sync_nn_to_net_to_recovery").await;

        fixture.fail_requests(app_err);

        for i in 0..10 {
            let cooldown_secs = cooldown::calc(&fixture.backoff, i + 1);
            let cooldown_duration = TimeDelta::seconds(cooldown_secs);
            fixture
                .assert_sync_fails(false, cooldown_duration, i + 1)
                .await;
        }

        fixture.fail_requests(network_err);

        let cur_err_streak = 10;
        let base_cooldown = TimeDelta::seconds(fixture.backoff.base_secs);
        for _ in 0..10 {
            fixture
                .assert_sync_fails(true, base_cooldown, cur_err_streak)
                .await;
        }

        fixture.http_client.set_list_all_deployments(|| Ok(vec![]));
        fixture
            .http_client
            .set_update_deployment(|| Ok(backend_api::models::Deployment::default()));

        for _ in 0..10 {
            fixture.assert_sync_succeeds().await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn network_error_preserves_err_streak() {
        let fixture = Fixture::new("sync_net_preserves_streak").await;

        fixture
            .http_client
            .set_list_all_deployments(|| Err(app_err()));

        for _ in 0..3 {
            fixture.syncer.sync().await.unwrap_err();
            fixture.reset_cooldown().await;
        }

        let state = fixture.syncer.get_sync_state().await.unwrap();
        assert_eq!(state.err_streak, 3);

        fixture.fail_requests(network_err);

        let base_cooldown = TimeDelta::seconds(fixture.backoff.base_secs);
        fixture.assert_sync_fails(true, base_cooldown, 3).await;
    }
}

pub mod sync_if_not_in_cooldown {
    use super::*;

    #[tokio::test]
    async fn skips_when_in_cooldown() {
        let fixture = Fixture::new("sync_if_not_in_cooldown_skip").await;

        fixture
            .syncer
            .set_sync_state(State {
                cooldown_ends_at: Utc::now() + TimeDelta::seconds(10),
                ..State::default()
            })
            .await
            .unwrap();

        fixture.syncer.sync_if_not_in_cooldown().await.unwrap();
        let state = fixture.syncer.get_sync_state().await.unwrap();
        assert_eq!(state.last_attempted_sync_at, DateTime::<Utc>::UNIX_EPOCH);
    }

    #[tokio::test]
    async fn syncs_when_not_in_cooldown() {
        let fixture = Fixture::new("sync_if_not_in_cooldown_run").await;

        let before = Utc::now();
        fixture.syncer.sync_if_not_in_cooldown().await.unwrap();
        let after = Utc::now();

        let state = fixture.syncer.get_sync_state().await.unwrap();
        let window = StateAssert::new(before, after);
        window.assert_between(state.last_attempted_sync_at, TimeDelta::zero());
    }
}
