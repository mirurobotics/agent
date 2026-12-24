// standard crates
use std::sync::Arc;
use std::time::Duration;

// internal crates
use crate::test_utils::{
    filesys::dirs as test_dirs,
    http_client::{app_err, network_err, MockClient},
    sync::{create_storage, create_token_manager},
    sync_fixtures::*,
};
use miru_daemon::authn::{TokenManager, TokenManagerExt};
use miru_daemon::cooldown;
use miru_daemon::deploy::{apply, fsm};
use miru_daemon::disk::Storage;
use miru_daemon::errors::*;
use miru_daemon::events::hub::{EventHub, SpawnOptions};
use miru_daemon::filesys::File;
use miru_daemon::http;
use miru_daemon::sync::syncer::{State, SyncerArgs, Worker};
use miru_daemon::sync::syncer_impl::SyncerImpl;
use miru_daemon::sync::{SyncErr, Syncer, SyncerExt};

// external crates
use chrono::{DateTime, TimeDelta, Utc};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

#[path = "syncer_sync_state_tests.rs"]
mod sync_state;

#[path = "syncer_syncing_tests.rs"]
mod syncing;

// ========================= FIXTURE ========================= //
struct Fixture {
    _dir: test_dirs::TempDir,
    http_client: Arc<MockClient>,
    storage: Arc<Storage>,
    syncer: Syncer,
    backoff: cooldown::Backoff,
    token_mngr: Arc<TokenManager>,
    sys_metadata_cache: File,
}

impl Fixture {
    async fn new(name: &str) -> Self {
        Self::new_with_backoff(
            name,
            cooldown::Backoff {
                base_secs: 1,
                growth_factor: 2,
                max_secs: 12 * 60 * 60,
            },
        )
        .await
    }

    async fn new_with_backoff(name: &str, backoff: cooldown::Backoff) -> Self {
        let dir = test_dirs::temp(name).unwrap();
        let auth_client = Arc::new(MockClient::default());
        let token_mngr_actor = create_token_manager(dir.dir(), auth_client.clone()).await;
        let token_mngr = Arc::new(token_mngr_actor.handle);
        let http_client = Arc::new(MockClient::default());
        let storage = Arc::new(create_storage(dir.dir()).await);
        let sys_metadata_cache = dir.file("system_metadata.json");

        let log_file = dir.file("events.jsonl");
        let event_hub = EventHub::spawn(log_file, SpawnOptions::default())
            .await
            .unwrap()
            .handle;

        let syncer = spawn(
            32,
            SyncerArgs {
                storage: storage.clone(),
                http_client: http_client.clone(),
                token_mngr: token_mngr.clone(),
                deploy_opts: apply::DeployOpts {
                    retry_policy: fsm::RetryPolicy::default(),
                },
                backoff,
                event_hub,
                sys_metadata_cache: sys_metadata_cache.clone(),
            },
        );

        Self {
            _dir: dir,
            http_client,
            storage,
            syncer,
            backoff,
            sys_metadata_cache,
            token_mngr,
        }
    }

    fn fail_requests(&self, make_err: fn() -> http::HTTPErr) {
        self.http_client
            .set_list_all_deployments(move || Err(make_err()));
        self.http_client
            .set_update_deployment(move || Err(make_err()));
    }

    async fn assert_sync_fails(
        &self,
        is_network_conn_err: bool,
        cooldown: TimeDelta,
        err_streak: u32,
    ) {
        let before = Utc::now();
        let error = self.syncer.sync().await.unwrap_err();
        let after = Utc::now();

        assert_eq!(error.is_network_conn_err(), is_network_conn_err);

        let state = self.syncer.get_sync_state().await.unwrap();
        let window = StateAssert::new(before, after);
        window.assert_failed(&state, cooldown, err_streak);
        self.assert_in_cooldown(&state).await;
        self.reset_cooldown().await;
    }

    async fn assert_sync_succeeds(&self) {
        let before = Utc::now();
        self.syncer.sync().await.unwrap();
        let after = Utc::now();

        let state = self.syncer.get_sync_state().await.unwrap();
        let window = StateAssert::new(before, after);
        let base_cooldown = TimeDelta::seconds(self.backoff.base_secs);
        window.assert_success(&state, base_cooldown, 0);
        self.assert_in_cooldown(&state).await;
        self.reset_cooldown().await;
    }

    async fn assert_in_cooldown(&self, state: &State) {
        assert_eq!(
            self.syncer.get_cooldown_ends_at().await.unwrap(),
            state.cooldown_ends_at
        );
        assert!(self.syncer.is_in_cooldown().await.unwrap());
    }

    async fn reset_cooldown(&self) {
        let state = self.syncer.get_sync_state().await.unwrap();
        self.syncer
            .set_sync_state(State {
                cooldown_ends_at: DateTime::<Utc>::UNIX_EPOCH,
                ..state
            })
            .await
            .unwrap();
    }
}

fn spawn(buffer_size: usize, args: SyncerArgs<MockClient, TokenManager>) -> Syncer {
    let (sender, receiver) = mpsc::channel(buffer_size);
    let worker = Worker::new(SyncerImpl::new(args), receiver);
    tokio::spawn(worker.run());
    Syncer::new(sender)
}

pub mod shutdown {
    use super::*;

    #[tokio::test]
    async fn shutdown() {
        let dir = test_dirs::temp("spawn").unwrap();
        let auth_client = Arc::new(MockClient::default());
        let token_mngr_actor = create_token_manager(dir.dir(), auth_client.clone()).await;

        let storage = Arc::new(create_storage(dir.dir()).await);

        let log_file = dir.file("events.jsonl");
        let event_hub = EventHub::spawn(log_file, SpawnOptions::default())
            .await
            .unwrap()
            .handle;

        let http_client = Arc::new(http::Client::new("doesntmatter").unwrap());
        let syncer_actor = Syncer::spawn(
            32,
            SyncerArgs {
                storage: storage.clone(),
                http_client: http_client.clone(),
                token_mngr: Arc::new(token_mngr_actor.handle),
                deploy_opts: apply::DeployOpts {
                    retry_policy: fsm::RetryPolicy::default(),
                },
                backoff: cooldown::Backoff {
                    base_secs: 15,
                    growth_factor: 2,
                    max_secs: 12 * 60 * 60,
                },
                event_hub,
                sys_metadata_cache: dir.file("system_metadata.json"),
            },
        )
        .unwrap();

        syncer_actor.handle.shutdown().await.unwrap();
        syncer_actor.worker_task.await.unwrap();
    }

    #[tokio::test]
    async fn command_dropped_by_the_worker_returns_receive_err() {
        let (sender, mut receiver) = mpsc::channel(1);
        let syncer = Syncer::new(sender);
        let worker_task = tokio::spawn(async move { drop(receiver.recv().await) });

        let err = syncer.sync().await.unwrap_err();
        assert!(matches!(err, SyncErr::ReceiveActorMessageErr(_)));
        worker_task.await.unwrap();
    }
}

#[path = "syncer_system_metadata_tests.rs"]
mod system_metadata;

#[path = "syncer_subscribe_tests.rs"]
mod subscribe;
