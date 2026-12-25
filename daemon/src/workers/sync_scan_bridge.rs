// standard crates
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

// internal crates
use crate::data_uploads::scan::{errors::ScanErr, ScannerExt};
use crate::disk;
use crate::sync::{
    syncer::{next_sync_event, SyncEvent},
    SyncerExt,
};

// external crates
use tracing::{error, info};

pub struct Storage {
    pub deployments: Arc<disk::Deployments>,
    pub releases: Arc<disk::Releases>,
    pub file_rules: Arc<disk::FileRules>,
}

pub async fn run<ScannerT: ScannerExt, SyncerT: SyncerExt>(
    scanner: &ScannerT,
    syncer: &SyncerT,
    storage: &Storage,
    mut shutdown_signal: Pin<Box<impl Future<Output = ()> + Send + 'static>>,
) {
    tokio::select! {
        _ = shutdown_signal.as_mut() => {
            info!("Sync-scan bridge worker shutdown complete");
        }
        _ = run_impl(scanner, syncer, storage) => {}
    }
}

async fn run_impl<ScannerT: ScannerExt, SyncerT: SyncerExt>(
    scanner: &ScannerT,
    syncer: &SyncerT,
    storage: &Storage,
) {
    info!("Running sync-scan bridge worker");

    let mut subscriber = match syncer.subscribe().await {
        Ok(subscriber) => subscriber,
        Err(err) => {
            error!("sync-scan bridge: error subscribing to syncer events: {err:?}; idling until shutdown");
            return idle_forever().await;
        }
    };

    // lint:allow(funccomment) — read before the first push, so a sync during it isn't missed
    let _ = subscriber.borrow_and_update();

    resolve_and_push(scanner, storage).await;

    let mut subscriber = Some(subscriber);
    while let Some(event) = next_sync_event(&mut subscriber).await {
        if matches!(event, SyncEvent::SyncSuccess) {
            resolve_and_push(scanner, storage).await;
        }
    }

    error!("sync-scan bridge: syncer event stream ended; worker idling until shutdown");
    idle_forever().await
}

async fn idle_forever() {
    std::future::pending::<()>().await
}

async fn resolve_and_push<ScannerT: ScannerExt>(scanner: &ScannerT, storage: &Storage) {
    let result =
        disk::file_rules_for_deployed(&storage.deployments, &storage.releases, &storage.file_rules)
            .await
            .map_err(disk_err_to_scan_err);
    match result {
        Ok(Some(disk::DeployedFileRules { deployment, rules })) => {
            if let Err(err) = scanner.update_rules(deployment, rules).await {
                error!("sync-scan bridge: failed to update scanner rules: {err:?}");
            }
        }
        Ok(None) => {
            if let Err(err) = scanner.clear_rules().await {
                error!("sync-scan bridge: failed to clear scanner rules: {err:?}");
            }
        }
        Err(err) => {
            error!("sync-scan bridge: failed to resolve active file rules: {err:?}");
        }
    }
}

fn disk_err_to_scan_err(err: disk::DiskErr) -> ScanErr {
    match err {
        disk::DiskErr::CacheErr(cache_err) => ScanErr::CacheErr(cache_err),
        disk::DiskErr::FileSysErr(filesys_err) => ScanErr::FileSysErr(filesys_err),
        other => ScanErr::InternalError(crate::data_uploads::scan::errors::InternalError {
            message: format!("unexpected disk error resolving file rules: {other:?}"),
            trace: crate::trace!(),
        }),
    }
}

#[cfg(test)]
#[path = "sync_scan_bridge_tests.rs"]
mod tests;
