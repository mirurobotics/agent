// internal crates
use crate::sync::syncer::tests::*;
use miru_daemon::filesys::Overwrite;
use miru_daemon::models::{DplActivity, DplErrStatus, DplTarget};
use miru_daemon::sync::syncer::{CooldownEnd, SyncEvent, SyncFailure};

// external crates
use tokio::sync::watch;

#[tokio::test(start_paused = true)]
async fn sync_success() {
    let fixture = Fixture::new("subscribe_sync_success").await;

    let subscriber = fixture.syncer.subscribe().await.unwrap();
    let handle = record_events(subscriber, 2);

    fixture.syncer.sync().await.unwrap();

    let cooldown_end = SyncEvent::CooldownEnd(CooldownEnd::SyncSuccess);
    let events = handle.await.unwrap();
    assert_eq!(events, vec![SyncEvent::SyncSuccess, cooldown_end]);
}

#[tokio::test(start_paused = true)]
async fn network_sync_failure() {
    let fixture = Fixture::new("subscribe_sync_failure").await;

    fixture.fail_requests(network_err);

    let subscriber = fixture.syncer.subscribe().await.unwrap();
    let handle = record_events(subscriber, 2);

    fixture.syncer.sync().await.unwrap_err();

    let failure = SyncEvent::SyncFailed(SyncFailure {
        is_network_conn_err: true,
    });
    let cooldown_end = SyncEvent::CooldownEnd(CooldownEnd::SyncFailure);
    let events = handle.await.unwrap();
    assert_eq!(events, vec![failure, cooldown_end]);
}

#[tokio::test(start_paused = true)]
async fn non_network_sync_failure() {
    let fixture = Fixture::new("subscribe_non_network_failure").await;

    fixture
        .http_client
        .set_list_all_deployments(|| Err(app_err()));

    let subscriber = fixture.syncer.subscribe().await.unwrap();
    let handle = record_events(subscriber, 2);

    fixture.syncer.sync().await.unwrap_err();

    let failure = SyncEvent::SyncFailed(SyncFailure {
        is_network_conn_err: false,
    });
    let cooldown_end = SyncEvent::CooldownEnd(CooldownEnd::SyncFailure);
    let events = handle.await.unwrap();
    assert_eq!(events, vec![failure, cooldown_end]);
}

#[tokio::test(start_paused = true)]
async fn deployment_wait_event() {
    let fixture = Fixture::new_with_backoff(
        "subscribe_deployment_wait",
        cooldown::Backoff {
            base_secs: 1,
            growth_factor: 2,
            max_secs: 12 * 60 * 60,
        },
    )
    .await;

    seed_waiting_deployment(&fixture).await;

    let mut subscriber = fixture.syncer.subscribe().await.unwrap();

    fixture.syncer.sync().await.unwrap();

    let state = fixture.syncer.get_sync_state().await.unwrap();
    let syncer_cooldown = state
        .cooldown_ends_at
        .signed_duration_since(state.last_synced_at);
    assert!(
        syncer_cooldown <= TimeDelta::seconds(2),
        "syncer cooldown should be ~1s (success_wait), got {:?}",
        syncer_cooldown
    );

    wait_for_cooldown_end(&mut subscriber, CooldownEnd::DeploymentWait).await;
}

#[tokio::test(start_paused = true)]
async fn success_cooldown_over_deployment_wait() {
    let fixture = Fixture::new_with_backoff(
        "subscribe_success_over_dpl",
        cooldown::Backoff {
            base_secs: 10,
            growth_factor: 2,
            max_secs: 12 * 60 * 60,
        },
    )
    .await;

    seed_waiting_deployment(&fixture).await;

    let mut subscriber = fixture.syncer.subscribe().await.unwrap();

    fixture.syncer.sync().await.unwrap();

    wait_for_cooldown_end(&mut subscriber, CooldownEnd::DeploymentWait).await;
    wait_for_cooldown_end(&mut subscriber, CooldownEnd::SyncSuccess).await;
}

fn record_events(
    mut subscriber: watch::Receiver<SyncEvent>,
    count: usize,
) -> JoinHandle<Vec<SyncEvent>> {
    tokio::spawn(async move {
        let mut events = Vec::new();
        tokio::time::timeout(Duration::from_secs(10), async {
            for _ in 0..count {
                subscriber.changed().await.unwrap();
                events.push(subscriber.borrow().clone());
            }
        })
        .await
        .expect("timed out waiting for sync events");
        events
    })
}

async fn wait_for_cooldown_end(
    subscriber: &mut watch::Receiver<SyncEvent>,
    cooldown_end: CooldownEnd,
) {
    let target = SyncEvent::CooldownEnd(cooldown_end);
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            subscriber.changed().await.unwrap();
            if *subscriber.borrow() == target {
                break;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {target:?}"));
}

async fn seed_waiting_deployment(fixture: &Fixture) {
    let seeded = miru_daemon::models::deployment::Deployment {
        id: "dpl_1".to_string(),
        activity_status: DplActivity::Queued,
        error_status: DplErrStatus::Retrying,
        target_status: DplTarget::Deployed,
        config_instance_ids: vec!["cfg_inst_1".to_string()],
        attempts: 1,
        cooldown_ends_at: Utc::now() + TimeDelta::seconds(5),
        ..Default::default()
    };
    fixture
        .storage
        .deployments
        .write("dpl_1".to_string(), seeded, |_, _| false, Overwrite::Allow)
        .await
        .unwrap();

    fixture
        .storage
        .cfg_insts
        .content
        .write(
            "cfg_inst_1".to_string(),
            "{}".to_string(),
            |_, _| false,
            Overwrite::Allow,
        )
        .await
        .unwrap();

    let backend_dep = backend_api::models::Deployment {
        id: "dpl_1".to_string(),
        config_instances: Some(vec![backend_api::models::ConfigInstance {
            id: "cfg_inst_1".to_string(),
            ..Default::default()
        }]),
        ..Default::default()
    };
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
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
