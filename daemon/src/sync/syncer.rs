// standard crates
use std::future;
use std::sync::Arc;

// internal crates
use crate::authn::{self, TokenManagerExt};
use crate::cooldown;
use crate::deploy::apply;
use crate::disk;
use crate::events;
use crate::filesys::File;
use crate::http;
use crate::sync::{errors::*, syncer_impl::SyncerImpl};
use crate::trace;

// external crates
use chrono::{DateTime, Utc};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tracing::{error, info};

macro_rules! dispatch {
    ($op:expr, $respond_to:expr, $msg:expr) => {{
        let result = $op;
        if $respond_to.send(result).is_err() {
            error!($msg);
        }
    }};
}

// =============================== SYNCER EVENTS ================================== //
#[derive(Debug, Clone, PartialEq)]
pub struct SyncFailure {
    pub is_network_conn_err: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CooldownEnd {
    SyncSuccess,
    SyncFailure,
    DeploymentWait,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SyncEvent {
    SyncSuccess,
    SyncFailed(SyncFailure),
    CooldownEnd(CooldownEnd),
}

/// Wait for the next sync event. A missing subscription remains pending so
/// subscribers can disable this branch without preventing their other work.
pub(crate) async fn next_sync_event(
    subscriber: &mut Option<watch::Receiver<SyncEvent>>,
) -> Option<SyncEvent> {
    let Some(subscriber) = subscriber.as_mut() else {
        return future::pending().await;
    };

    if subscriber.changed().await.is_err() {
        return None;
    }

    let event = subscriber.borrow_and_update().clone();
    Some(event)
}

// ================================ ARGS AND STATE ================================= //
pub struct SyncerArgs<HTTPClientT, TokenManagerT: TokenManagerExt> {
    pub storage: Arc<disk::Storage>,
    pub http_client: Arc<HTTPClientT>,
    pub token_mngr: Arc<TokenManagerT>,
    pub deploy_opts: apply::DeployOpts,
    pub backoff: cooldown::Backoff,
    pub event_hub: events::EventHub,
    pub sys_metadata_cache: File,
}

#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub last_attempted_sync_at: DateTime<Utc>,
    pub last_synced_at: DateTime<Utc>,
    pub cooldown_ends_at: DateTime<Utc>,
    pub err_streak: u32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            last_attempted_sync_at: DateTime::<Utc>::UNIX_EPOCH,
            last_synced_at: DateTime::<Utc>::UNIX_EPOCH,
            cooldown_ends_at: DateTime::<Utc>::UNIX_EPOCH,
            err_streak: 0,
        }
    }
}

impl State {
    pub fn is_in_cooldown(&self) -> bool {
        Utc::now() < self.cooldown_ends_at
    }
}

// ================================ WORKER AND HANDLE ============================== //
#[allow(async_fn_in_trait)]
pub trait SyncerExt {
    async fn shutdown(&self) -> Result<(), SyncErr>;
    async fn get_sync_state(&self) -> Result<State, SyncErr>;
    async fn is_in_cooldown(&self) -> Result<bool, SyncErr>;
    async fn get_cooldown_ends_at(&self) -> Result<DateTime<Utc>, SyncErr>;
    async fn get_last_attempted_sync_at(&self) -> Result<DateTime<Utc>, SyncErr>;
    async fn sync(&self) -> Result<(), SyncErr>;
    async fn sync_if_not_in_cooldown(&self) -> Result<(), SyncErr>;
    async fn subscribe(&self) -> Result<watch::Receiver<SyncEvent>, SyncErr>;
}

pub enum Command {
    Shutdown {
        respond_to: oneshot::Sender<Result<(), SyncErr>>,
    },
    GetSyncState {
        respond_to: oneshot::Sender<Result<State, SyncErr>>,
    },
    #[cfg(test)]
    SetSyncState {
        state: State,
        respond_to: oneshot::Sender<Result<(), SyncErr>>,
    },
    SyncIfNotInCooldown {
        respond_to: oneshot::Sender<Result<(), SyncErr>>,
    },
    Sync {
        respond_to: oneshot::Sender<Result<(), SyncErr>>,
    },
    Subscribe {
        respond_to: oneshot::Sender<Result<watch::Receiver<SyncEvent>, SyncErr>>,
    },
}

pub struct Worker<HTTPClientT: Send> {
    syncer: SyncerImpl<HTTPClientT>,
    receiver: mpsc::Receiver<Command>,
}

impl<HTTPClientT: Send> Worker<HTTPClientT> {
    pub fn new(syncer: SyncerImpl<HTTPClientT>, receiver: mpsc::Receiver<Command>) -> Self {
        Self { syncer, receiver }
    }
}

impl<HTTPClientT: http::ClientI> Worker<HTTPClientT> {
    // lint:allow(funclen) — actor dispatch table; one arm per Command variant
    pub async fn run(mut self) {
        while let Some(cmd) = self.receiver.recv().await {
            match cmd {
                Command::Shutdown { respond_to } => {
                    dispatch!(Ok(()), respond_to, "Actor failed to send shutdown response");
                    break;
                }
                Command::GetSyncState { respond_to } => {
                    dispatch!(
                        self.syncer.get_sync_state().await,
                        respond_to,
                        "Actor failed to send state response"
                    );
                }
                #[cfg(test)]
                Command::SetSyncState { state, respond_to } => {
                    self.syncer.set_sync_state(state);
                    dispatch!(
                        Ok(()),
                        respond_to,
                        "Actor failed to send set sync state response"
                    );
                }
                Command::SyncIfNotInCooldown { respond_to } => {
                    dispatch!(
                        self.syncer.sync_if_not_in_cooldown().await,
                        respond_to,
                        "Actor failed to send sync if not in cooldown response"
                    );
                }
                Command::Sync { respond_to } => {
                    dispatch!(
                        self.syncer.sync().await,
                        respond_to,
                        "Actor failed to send sync response"
                    );
                }
                Command::Subscribe { respond_to } => {
                    dispatch!(
                        self.syncer.subscribe(),
                        respond_to,
                        "Actor failed to send subscribe response"
                    );
                }
            }
        }
    }
}

#[derive(Debug)]
pub struct Syncer {
    sender: mpsc::Sender<Command>,
}

impl Syncer {
    pub fn spawn(
        buffer_size: usize,
        args: SyncerArgs<http::Client, authn::TokenManager>,
    ) -> Result<(Self, JoinHandle<()>), SyncErr> {
        let (sender, receiver) = mpsc::channel(buffer_size);
        let worker = Worker {
            syncer: SyncerImpl::new(args),
            receiver,
        };
        let worker_handle = tokio::spawn(worker.run());
        Ok((Self { sender }, worker_handle))
    }

    pub fn new(sender: mpsc::Sender<Command>) -> Self {
        Self { sender }
    }

    async fn send_command<R>(
        &self,
        cmd: impl FnOnce(oneshot::Sender<R>) -> Command,
    ) -> Result<R, SyncErr> {
        let (send, recv) = oneshot::channel();
        self.sender.send(cmd(send)).await.map_err(|err| {
            SyncErr::SendActorMessageErr(SendActorMessageErr {
                source: Box::new(err),
                trace: trace!(),
            })
        })?;
        recv.await.map_err(|err| {
            SyncErr::ReceiveActorMessageErr(ReceiveActorMessageErr {
                source: Box::new(err),
                trace: trace!(),
            })
        })
    }

    #[cfg(test)]
    pub(crate) async fn set_sync_state(&self, state: State) -> Result<(), SyncErr> {
        self.send_command(|tx| Command::SetSyncState {
            state,
            respond_to: tx,
        })
        .await?
    }
}

impl SyncerExt for Syncer {
    async fn shutdown(&self) -> Result<(), SyncErr> {
        self.send_command(|tx| Command::Shutdown { respond_to: tx })
            .await??;
        info!("Syncer shutdown complete");
        Ok(())
    }

    async fn get_sync_state(&self) -> Result<State, SyncErr> {
        self.send_command(|tx| Command::GetSyncState { respond_to: tx })
            .await?
    }

    async fn is_in_cooldown(&self) -> Result<bool, SyncErr> {
        let state = self.get_sync_state().await?;
        Ok(state.is_in_cooldown())
    }

    async fn get_cooldown_ends_at(&self) -> Result<DateTime<Utc>, SyncErr> {
        let state = self.get_sync_state().await?;
        Ok(state.cooldown_ends_at)
    }

    async fn get_last_attempted_sync_at(&self) -> Result<DateTime<Utc>, SyncErr> {
        let state = self.get_sync_state().await?;
        Ok(state.last_attempted_sync_at)
    }

    async fn sync_if_not_in_cooldown(&self) -> Result<(), SyncErr> {
        self.send_command(|tx| Command::SyncIfNotInCooldown { respond_to: tx })
            .await?
    }

    async fn sync(&self) -> Result<(), SyncErr> {
        self.send_command(|tx| Command::Sync { respond_to: tx })
            .await?
    }

    async fn subscribe(&self) -> Result<watch::Receiver<SyncEvent>, SyncErr> {
        self.send_command(|tx| Command::Subscribe { respond_to: tx })
            .await?
    }
}

#[cfg(test)]
mod tests {
    // standard crates
    use std::sync::Arc;
    use std::time::Duration;

    // internal crates
    use crate::test_utils::{
        filesys::dirs as test_dirs,
        http_client::{Call, MockClient},
        sync::{create_storage, create_token_manager},
        sync_helpers::*,
    };
    use miru_daemon::authn::{TokenManager, TokenManagerExt};
    use miru_daemon::cooldown;
    use miru_daemon::deploy::{apply, fsm};
    use miru_daemon::disk::Storage;
    use miru_daemon::errors::*;
    use miru_daemon::events::hub::{EventHub, SpawnOptions};
    use miru_daemon::filesys::{File, Overwrite};
    use miru_daemon::http;
    use miru_daemon::http::errors::{HTTPErr, MockErr};
    use miru_daemon::models::{DplActivity, DplErrStatus, DplTarget};
    use miru_daemon::sync::syncer::{
        CooldownEnd, State, SyncEvent, SyncFailure, SyncerArgs, Worker,
    };
    use miru_daemon::sync::syncer_impl::SyncerImpl;
    use miru_daemon::sync::{SyncErr, Syncer, SyncerExt};

    // external crates
    use chrono::{DateTime, TimeDelta, Utc};
    use tokio::sync::{mpsc, watch};
    use tokio::task::JoinHandle;

    fn spawn(
        buffer_size: usize,
        args: SyncerArgs<MockClient, TokenManager>,
    ) -> Result<(Syncer, JoinHandle<()>), SyncErr> {
        let (sender, receiver) = mpsc::channel(buffer_size);
        let worker = Worker::new(SyncerImpl::new(args), receiver);
        let worker_handle = tokio::spawn(worker.run());
        Ok((Syncer::new(sender), worker_handle))
    }

    fn http_err(is_network_conn_err: bool) -> HTTPErr {
        HTTPErr::MockErr(MockErr {
            is_network_conn_err,
        })
    }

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
            let (token_mngr, _) = create_token_manager(dir.dir(), auth_client.clone()).await;
            let token_mngr = Arc::new(token_mngr);
            let http_client = Arc::new(MockClient::default());
            let storage = Arc::new(create_storage(dir.dir()).await);
            let sys_metadata_cache = dir.file("system_metadata.json");

            let log_file = dir.file("events.jsonl");
            let (event_hub, _hub_handle) = EventHub::spawn(log_file, SpawnOptions::default())
                .await
                .unwrap();

            let (syncer, _) = spawn(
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
            )
            .unwrap();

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

        fn fail_requests(&self, is_network_conn_err: bool) {
            self.http_client
                .set_list_all_deployments(move || Err(http_err(is_network_conn_err)));
            self.http_client
                .set_update_deployment(move || Err(http_err(is_network_conn_err)));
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

            // check error type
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
            // double check sync state functions
            assert_eq!(
                self.syncer.get_cooldown_ends_at().await.unwrap(),
                state.cooldown_ends_at
            );
            assert!(self.syncer.is_in_cooldown().await.unwrap());
        }

        /// Reset cooldown so the next sync() won't be rejected.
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
            // in cooldown (cooldown_ends_at is in the future)
            let state = State {
                last_attempted_sync_at: Utc::now(),
                last_synced_at: Utc::now(),
                cooldown_ends_at: Utc::now() + TimeDelta::seconds(10),
                err_streak: 0,
            };
            assert!(state.is_in_cooldown());

            // not in cooldown (cooldown_ends_at is in the past)
            let state = State {
                last_attempted_sync_at: Utc::now(),
                last_synced_at: Utc::now(),
                cooldown_ends_at: Utc::now() - TimeDelta::seconds(10),
                err_streak: 0,
            };
            assert!(!state.is_in_cooldown());
        }
    }

    pub mod shutdown {
        use super::*;

        #[tokio::test]
        async fn shutdown() {
            let dir = test_dirs::temp("spawn").unwrap();
            let auth_client = Arc::new(MockClient::default());
            let (token_mngr, _) = create_token_manager(dir.dir(), auth_client.clone()).await;

            let storage = Arc::new(create_storage(dir.dir()).await);

            let log_file = dir.file("events.jsonl");
            let (event_hub, _hub_handle) = EventHub::spawn(log_file, SpawnOptions::default())
                .await
                .unwrap();

            let http_client = Arc::new(http::Client::new("doesntmatter").unwrap());
            let (syncer, worker_handler) = Syncer::spawn(
                32,
                SyncerArgs {
                    storage: storage.clone(),
                    http_client: http_client.clone(),
                    token_mngr: Arc::new(token_mngr),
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

            syncer.shutdown().await.unwrap();
            worker_handler.await.unwrap();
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
            // Default state has cooldown_ends_at = UNIX_EPOCH → not in cooldown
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

    pub mod sync_success {
        use super::*;

        #[tokio::test]
        async fn deployments() {
            let fixture = Fixture::new("sync_deployments").await;

            // define a backend deployment with an embedded config instance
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
                .set_list_all_deployments(|| Err(http_err(false)));

            // cause 3 non-network failures
            for _ in 0..3 {
                fixture.syncer.sync().await.unwrap_err();
                fixture.reset_cooldown().await;
            }

            let state = fixture.syncer.get_sync_state().await.unwrap();
            assert_eq!(state.err_streak, 3);

            // fix the mock to succeed
            fixture.http_client.set_list_all_deployments(|| Ok(vec![]));

            // sync successfully
            fixture.assert_sync_succeeds().await;
        }
    }

    pub mod sync_failure {
        use super::*;

        #[tokio::test]
        async fn in_cooldown_error() {
            let fixture = Fixture::new("sync_in_cooldown_error").await;

            // set the syncer state to be in cooldown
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

            // Shut down the token manager so get_token() fails with AuthnErr
            fixture.token_mngr.shutdown().await.unwrap();
            // Give the actor a moment to stop
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;

            let error = fixture.syncer.sync().await.unwrap_err();

            // check error type
            assert!(matches!(error, SyncErr::AuthnErr(_)));

            // err_streak should be incremented (non-network error)
            let state = fixture.syncer.get_sync_state().await.unwrap();
            assert_eq!(state.err_streak, 1);

            // no HTTP calls should have been made (sync_impl exits early)
            assert_eq!(fixture.http_client.call_count(Call::ListDeployments), 0);
            assert_eq!(fixture.http_client.call_count(Call::UpdateDevice), 0);
        }

        #[tokio::test(start_paused = true)]
        async fn network_error() {
            let fixture = Fixture::new("sync_network_error").await;

            fixture.fail_requests(true);

            let base_cooldown = TimeDelta::seconds(fixture.backoff.base_secs);
            for _ in 0..10 {
                fixture.assert_sync_fails(true, base_cooldown, 0).await;
            }
        }

        #[tokio::test]
        async fn non_network_error() {
            let fixture = Fixture::new("sync_non_network_error").await;

            // all errors need to be a network connection error for the syncer to return a
            // network connection error so only set one false to test this
            fixture
                .http_client
                .set_list_all_deployments(|| Err(http_err(false)));
            fixture
                .http_client
                .set_update_deployment(|| Err(http_err(true)));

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

            fixture.fail_requests(false);

            // non-network connection errors
            for i in 0..10 {
                let cooldown_secs = cooldown::calc(&fixture.backoff, i + 1);
                let cooldown_duration = TimeDelta::seconds(cooldown_secs);
                fixture
                    .assert_sync_fails(false, cooldown_duration, i + 1)
                    .await;
            }

            // set the http client to return a network connection error
            fixture.fail_requests(true);

            // network connection errors
            let cur_err_streak = 10;
            let base_cooldown = TimeDelta::seconds(fixture.backoff.base_secs);
            for _ in 0..10 {
                fixture
                    .assert_sync_fails(true, base_cooldown, cur_err_streak)
                    .await;
            }

            // set the http client to not return an error
            fixture.http_client.set_list_all_deployments(|| Ok(vec![]));
            fixture
                .http_client
                .set_update_deployment(|| Ok(backend_api::models::Deployment::default()));

            // recovery
            for _ in 0..10 {
                fixture.assert_sync_succeeds().await;
            }
        }

        #[tokio::test(start_paused = true)]
        async fn network_error_preserves_err_streak() {
            let fixture = Fixture::new("sync_net_preserves_streak").await;

            fixture
                .http_client
                .set_list_all_deployments(|| Err(http_err(false)));

            // Cause 3 non-network failures to build up err_streak = 3
            for _ in 0..3 {
                fixture.syncer.sync().await.unwrap_err();
                fixture.reset_cooldown().await;
            }

            let state = fixture.syncer.get_sync_state().await.unwrap();
            assert_eq!(state.err_streak, 3);

            // Switch mock to network error
            fixture.fail_requests(true);

            // err_streak should be unchanged (not incremented, not reset)
            let base_cooldown = TimeDelta::seconds(fixture.backoff.base_secs);
            fixture.assert_sync_fails(true, base_cooldown, 3).await;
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
                .set_list_all_deployments(|| Err(http_err(true)));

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
                .set_list_all_deployments(|| Err(http_err(false)));

            fixture.syncer.sync().await.unwrap_err();

            assert_eq!(fixture.http_client.call_count(Call::UpdateDevice), 1);
            let cached = cache::read(&fixture.sys_metadata_cache).await.unwrap();
            assert_eq!(cached, Some(models::system_metadata()));
        }

        #[tokio::test]
        async fn failure_does_not_fail_sync() {
            let fixture = Fixture::new("sync_system_metadata_failure").await;
            fixture
                .http_client
                .set_update_device(|| Err(http_err(false)));

            fixture.assert_sync_succeeds().await;

            assert_eq!(fixture.http_client.call_count(Call::UpdateDevice), 1);
            let cached = cache::read(&fixture.sys_metadata_cache).await.unwrap();
            assert_eq!(cached, None);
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

    pub mod subscribe {
        use super::*;

        #[tokio::test(start_paused = true)]
        async fn sync_success() {
            let fixture = Fixture::new("subscribe_sync_success").await;

            let subscriber = fixture.syncer.subscribe().await.unwrap();
            let handle = record_events(subscriber, 2);

            fixture.syncer.sync().await.unwrap();

            // expect two events: 1. sync success -> 2. cooldown ended
            let cooldown_end = SyncEvent::CooldownEnd(CooldownEnd::SyncSuccess);
            let events = handle.await.unwrap();
            assert_eq!(events, vec![SyncEvent::SyncSuccess, cooldown_end]);
        }

        #[tokio::test(start_paused = true)]
        async fn network_sync_failure() {
            let fixture = Fixture::new("subscribe_sync_failure").await;

            fixture.fail_requests(true);

            let subscriber = fixture.syncer.subscribe().await.unwrap();
            let handle = record_events(subscriber, 2);

            fixture.syncer.sync().await.unwrap_err();

            // expect two events: 1. sync failure -> 2. cooldown ended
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
                .set_list_all_deployments(|| Err(http_err(false)));

            let subscriber = fixture.syncer.subscribe().await.unwrap();
            let handle = record_events(subscriber, 2);

            fixture.syncer.sync().await.unwrap_err();

            // expect two events: 1. sync failure -> 2. cooldown ended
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
                // backoff.base_secs = 1 → success_wait = 1s
                // deployment_wait ~5s is scheduled separately
                cooldown::Backoff {
                    base_secs: 1,
                    growth_factor: 2,
                    max_secs: 12 * 60 * 60,
                },
            )
            .await;

            // Pre-seed deployment with future cooldown (5s)
            seed_waiting_deployment(&fixture).await;

            let mut subscriber = fixture.syncer.subscribe().await.unwrap();

            fixture.syncer.sync().await.unwrap();

            // The syncer's own cooldown uses only the success_wait (1s),
            // independent of the deployment's cooldown (5s). Verify the
            // syncer's cooldown is short (success_wait = 1s, not 5s).
            let state = fixture.syncer.get_sync_state().await.unwrap();
            let syncer_cooldown = state
                .cooldown_ends_at
                .signed_duration_since(state.last_synced_at);
            assert!(
                syncer_cooldown <= TimeDelta::seconds(2),
                "syncer cooldown should be ~1s (success_wait), got {:?}",
                syncer_cooldown
            );

            // The DeploymentWait notification is scheduled separately and
            // fires after the deployment's cooldown (~5s + 1s grace).
            wait_for_cooldown_end(&mut subscriber, CooldownEnd::DeploymentWait).await;
        }

        #[tokio::test(start_paused = true)]
        async fn success_cooldown_over_deployment_wait() {
            let fixture = Fixture::new_with_backoff(
                "subscribe_success_over_dpl",
                // backoff.base_secs = 10 → success_wait = 10s > deployment_wait ~5s
                // Both SyncSuccess and DeploymentWait cooldown end notifications
                // fire independently. DeploymentWait fires first (~6s), then
                // SyncSuccess (~11s).
                cooldown::Backoff {
                    base_secs: 10,
                    growth_factor: 2,
                    max_secs: 12 * 60 * 60,
                },
            )
            .await;

            // Pre-seed deployment with short cooldown (5s < base_secs)
            seed_waiting_deployment(&fixture).await;

            let mut subscriber = fixture.syncer.subscribe().await.unwrap();

            fixture.syncer.sync().await.unwrap();

            // Both notifications fire: DeploymentWait (~5+1=6s) and
            // SyncSuccess (~10+1=11s).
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

            // Pre-cache content so content pull doesn't fail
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

            // Backend returns matching deployment with expanded CIs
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
    }

    mod next_sync_event {
        use super::super::*;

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
}
