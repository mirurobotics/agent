// internal crates
use crate::actor::SpawnedActor;
use crate::calibrations::{
    errors::{CalibrationsErr, ReceiveActorMessageErr, SendActorMessageErr},
    latest_impl::{Filter, LatestStoreImpl},
    report::{Report, ReportMetadata},
};
use crate::disk::layout::LatestCalsLayout;
use crate::trace;

// external crates
use chrono::{DateTime, Utc};
use tokio::sync::{mpsc, oneshot};
use tracing::{error, info};
use uuid::Uuid;

/// The most keys the store holds in the agent.
pub const DEFAULT_CAPACITY: usize = 1000;

// ================================== WORKER ======================================= //
enum Command {
    Put {
        metadata: Box<ReportMetadata>,
        data: String,
        respond_to: oneshot::Sender<Result<(), CalibrationsErr>>,
    },
    PutIfNewer {
        metadata: Box<ReportMetadata>,
        data: String,
        respond_to: oneshot::Sender<Result<bool, CalibrationsErr>>,
    },
    List {
        filter: Filter,
        respond_to: oneshot::Sender<Result<Vec<ReportMetadata>, CalibrationsErr>>,
    },
    Get {
        report_id: Uuid,
        respond_to: oneshot::Sender<Result<Report, CalibrationsErr>>,
    },
    Invalidate {
        report_id: Uuid,
        invalidated_at: DateTime<Utc>,
        respond_to: oneshot::Sender<Result<ReportMetadata, CalibrationsErr>>,
    },
    Shutdown {
        respond_to: oneshot::Sender<()>,
    },
}

struct Worker {
    receiver: mpsc::Receiver<Command>,
    store: LatestStoreImpl,
}

impl Worker {
    // lint:allow(funclen) — actor dispatch table; one arm per Command variant
    async fn run(mut self) {
        self.store.prune_orphaned_contents().await;
        while let Some(cmd) = self.receiver.recv().await {
            match cmd {
                Command::Put {
                    metadata,
                    data,
                    respond_to,
                } => {
                    let result = self.store.put(*metadata, &data).await;
                    respond(respond_to, result, "put");
                }
                Command::PutIfNewer {
                    metadata,
                    data,
                    respond_to,
                } => {
                    let result = self.store.put_if_newer(*metadata, &data).await;
                    respond(respond_to, result, "put if newer");
                }
                Command::List { filter, respond_to } => {
                    let result = self.store.list(&filter).await;
                    respond(respond_to, result, "list");
                }
                Command::Get {
                    report_id,
                    respond_to,
                } => {
                    let result = self.store.get(report_id).await;
                    respond(respond_to, result, "get");
                }
                Command::Invalidate {
                    report_id,
                    invalidated_at,
                    respond_to,
                } => {
                    let result = self.store.invalidate(report_id, invalidated_at).await;
                    respond(respond_to, result, "invalidate");
                }
                Command::Shutdown { respond_to } => {
                    respond(respond_to, (), "shutdown");
                    break;
                }
            }
        }
        info!("calibrations: latest store shutdown complete");
    }
}

fn respond<T>(respond_to: oneshot::Sender<T>, value: T, operation: &str) {
    if respond_to.send(value).is_err() {
        error!("calibrations: failed to send the latest store's {operation} response");
    }
}

// ================================== HANDLE ======================================= //
/// Handle to the worker that is the store's only writer; clones share the worker.
#[derive(Clone, Debug)]
pub struct LatestStore {
    sender: mpsc::Sender<Command>,
}

impl LatestStore {
    /// Deletes content no entry names before serving a command.
    pub fn spawn(
        buffer_size: usize,
        layout: LatestCalsLayout,
        capacity: usize,
    ) -> SpawnedActor<Self> {
        let (sender, receiver) = mpsc::channel(buffer_size);
        let worker = Worker {
            receiver,
            store: LatestStoreImpl::new(layout, capacity),
        };
        SpawnedActor {
            handle: Self { sender },
            worker_task: tokio::spawn(worker.run()),
        }
    }

    /// Rejects a new key past the capacity; a partial failure leaves only content no entry names.
    pub async fn put(&self, metadata: ReportMetadata, data: &str) -> Result<(), CalibrationsErr> {
        self.send_command("put", |respond_to| Command::Put {
            metadata: Box::new(metadata),
            data: data.to_string(),
            respond_to,
        })
        .await?
    }

    /// Keeps an entry reported at the same time or later; returns whether it wrote.
    pub async fn put_if_newer(
        &self,
        metadata: ReportMetadata,
        data: &str,
    ) -> Result<bool, CalibrationsErr> {
        self.send_command("put if newer", |respond_to| Command::PutIfNewer {
            metadata: Box::new(metadata),
            data: data.to_string(),
            respond_to,
        })
        .await?
    }

    /// The entries `filter` matches, ordered by key.
    pub async fn list(&self, filter: &Filter) -> Result<Vec<ReportMetadata>, CalibrationsErr> {
        self.send_command("list", |respond_to| Command::List {
            filter: filter.clone(),
            respond_to,
        })
        .await?
    }

    /// Not found unless an entry has that `report_id` and its content exists.
    pub async fn get(&self, report_id: Uuid) -> Result<Report, CalibrationsErr> {
        self.send_command("get", |respond_to| Command::Get {
            report_id,
            respond_to,
        })
        .await?
    }

    /// Not found unless an entry has that `report_id`; an already invalid entry is unchanged.
    pub async fn invalidate(
        &self,
        report_id: Uuid,
        invalidated_at: DateTime<Utc>,
    ) -> Result<ReportMetadata, CalibrationsErr> {
        self.send_command("invalidate", |respond_to| Command::Invalidate {
            report_id,
            invalidated_at,
            respond_to,
        })
        .await?
    }

    /// Stop the worker. Calls through any clone then fail.
    pub async fn shutdown(&self) -> Result<(), CalibrationsErr> {
        info!("calibrations: shutting down latest store...");
        self.send_command("shutdown", |respond_to| Command::Shutdown { respond_to })
            .await
    }

    async fn send_command<R>(
        &self,
        operation: &str,
        make_cmd: impl FnOnce(oneshot::Sender<R>) -> Command,
    ) -> Result<R, CalibrationsErr> {
        let (send, recv) = oneshot::channel();
        self.sender.send(make_cmd(send)).await.map_err(|err| {
            error!(
                "calibrations: failed to send the {operation} command to the latest store: {err}"
            );
            CalibrationsErr::SendActorMessageErr(SendActorMessageErr {
                source: Box::new(err),
                trace: trace!(),
            })
        })?;
        recv.await.map_err(|err| {
            error!("calibrations: failed to receive the {operation} response from the latest store: {err}");
            CalibrationsErr::ReceiveActorMessageErr(ReceiveActorMessageErr {
                source: Box::new(err),
                trace: trace!(),
            })
        })
    }
}
