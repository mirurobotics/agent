// standard crates
use std::sync::Arc;

// internal crates
use crate::actor::SpawnedActor;
use crate::authn;
use crate::data_uploads::{
    retention,
    scan::{self, state::ScanSnapshotFile, ScannerArgs},
    upload,
};
use crate::disk;
use crate::http;
use crate::server;

pub(super) struct DataUploadActors {
    pub(super) deleter: SpawnedActor<Arc<retention::Deleter>>,
    pub(super) uploader: SpawnedActor<Arc<upload::Uploader>>,
    pub(super) scanner: SpawnedActor<scan::Scanner>,
}

pub(super) async fn init_data_uploads(
    layout: &disk::Layout,
    http_client: Arc<http::Client>,
    token_mngr: Arc<authn::TokenManager>,
) -> Result<DataUploadActors, server::ServerErr> {
    let deleter_actor = init_deleter(layout).await?;
    let deleter = Arc::new(deleter_actor.handle);
    let uploader_actor = init_uploader(layout, http_client, token_mngr, deleter.clone()).await?;
    let uploader = Arc::new(uploader_actor.handle);

    let sinks: Vec<Arc<dyn scan::StableFileSink>> = vec![
        Arc::new(upload::UploadStableFileSink::new(uploader.clone())),
        Arc::new(retention::RetentionStableFileSink::new(deleter.clone())),
    ];
    let scanner = init_scanner(layout, sinks).await?;

    Ok(DataUploadActors {
        deleter: SpawnedActor {
            handle: deleter,
            worker_task: deleter_actor.worker_task,
        },
        uploader: SpawnedActor {
            handle: uploader,
            worker_task: uploader_actor.worker_task,
        },
        scanner,
    })
}

// A snapshot-file error only costs persistence: a bad disk must not brick config deployment.
async fn init_scanner(
    layout: &disk::Layout,
    sinks: Vec<Arc<dyn scan::StableFileSink>>,
) -> Result<SpawnedActor<scan::Scanner>, server::ServerErr> {
    let snapshot_file = match ScanSnapshotFile::new_with_default(
        layout.scanner_snapshot(),
        Default::default(),
    )
    .await
    {
        Ok(file) => Some(file),
        Err(err) => {
            tracing::error!(
                "failed to initialize scanner snapshot file; scanning will run without persistence: {err}"
            );
            None
        }
    };

    let args = ScannerArgs {
        snapshot_file,
        sinks,
        ..ScannerArgs::default()
    };
    Ok(scan::Scanner::spawn(64, args)?)
}

async fn init_deleter(
    layout: &disk::Layout,
) -> Result<SpawnedActor<retention::Deleter>, server::ServerErr> {
    let snapshot_file = match retention::DeleteQueueSnapshotFile::new_with_default(
        layout.delete_queue(),
        Default::default(),
    )
    .await
    {
        Ok(file) => Some(file),
        Err(err) => {
            tracing::error!(
                "failed to initialize delete queue snapshot file; deletions will run without persistence: {err}"
            );
            None
        }
    };

    let args = retention::DeleterArgs {
        snapshot_file,
        ..retention::DeleterArgs::default()
    };
    Ok(retention::Deleter::spawn(64, args)?)
}

async fn init_uploader(
    layout: &disk::Layout,
    http_client: Arc<http::Client>,
    token_mngr: Arc<authn::TokenManager>,
    deleter: Arc<retention::Deleter>,
) -> Result<SpawnedActor<upload::Uploader>, server::ServerErr> {
    let snapshot_file = match upload::QueueSnapshotFile::new_with_default(
        layout.upload_queue(),
        Default::default(),
    )
    .await
    {
        Ok(file) => Some(file),
        Err(err) => {
            tracing::error!(
                "failed to initialize upload queue snapshot file; uploads will run without persistence: {err}"
            );
            None
        }
    };

    let executor = Arc::new(upload::LiveExecutor::new(
        http_client,
        token_mngr,
        upload::SdkTransfer::default(),
    ));
    Ok(upload::Uploader::spawn(
        64,
        executor,
        deleter,
        upload::UploaderOptions::default(),
        snapshot_file,
        |wait| tokio::time::sleep(wait),
        chrono::Utc::now,
    )?)
}
