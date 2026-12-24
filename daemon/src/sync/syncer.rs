// standard crates
use std::future;
use std::sync::Arc;

// internal crates
use crate::actor::SpawnedActor;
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

// Without a subscription this stays pending, so a `select!` caller's other branches still run.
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

impl SyncerExt for Syncer {
    async fn shutdown(&self) -> Result<(), SyncErr> {
        self.send_command(|tx| Command::Shutdown { respond_to: tx })
            .await??;
        info!("Syncer shutdown complete");
        Ok(())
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

    async fn get_sync_state(&self) -> Result<State, SyncErr> {
        self.send_command(|tx| Command::GetSyncState { respond_to: tx })
            .await?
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

impl Syncer {
    pub fn spawn(
        buffer_size: usize,
        args: SyncerArgs<http::Client, authn::TokenManager>,
    ) -> Result<SpawnedActor<Self>, SyncErr> {
        let (sender, receiver) = mpsc::channel(buffer_size);
        let worker = Worker {
            syncer: SyncerImpl::new(args),
            receiver,
        };
        Ok(SpawnedActor {
            handle: Self { sender },
            worker_task: tokio::spawn(worker.run()),
        })
    }

    pub fn new(sender: mpsc::Sender<Command>) -> Self {
        Self { sender }
    }

    #[cfg(test)]
    pub(crate) async fn set_sync_state(&self, state: State) -> Result<(), SyncErr> {
        self.send_command(|tx| Command::SetSyncState {
            state,
            respond_to: tx,
        })
        .await?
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
}

#[cfg(test)]
#[path = "syncer_tests.rs"]
mod tests;
