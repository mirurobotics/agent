// standard crates
use std::sync::Arc;

// internal crates
use crate::authn;
use crate::data_uploads::{
    retention,
    scan::{self, state::ScanSnapshotFile, ScannerArgs},
    upload,
};
use crate::disk;
use crate::http;
use crate::server;

type DataUploadActors = (
    Arc<retention::Deleter>,
    Arc<upload::Uploader>,
    Arc<scan::Scanner>,
    [tokio::task::JoinHandle<()>; 3],
);

pub(super) async fn init_data_uploads(
    layout: &disk::Layout,
    http_client: Arc<http::Client>,
    token_mngr: Arc<authn::TokenManager>,
) -> Result<DataUploadActors, server::ServerErr> {
    let (deleter, deleter_handle) = init_deleter(layout).await?;
    let (uploader, uploader_handle) =
        init_uploader(layout, http_client, token_mngr, deleter.clone()).await?;

    let sinks: Vec<Arc<dyn scan::StableFileSink>> = vec![
        Arc::new(upload::UploadStableFileSink::new(uploader.clone())),
        Arc::new(retention::RetentionStableFileSink::new(deleter.clone())),
    ];
    let (scanner, scanner_handle) = init_scanner(layout, sinks).await?;

    Ok((
        deleter,
        uploader,
        scanner,
        [scanner_handle, deleter_handle, uploader_handle],
    ))
}

// A snapshot-file error only costs persistence: a bad disk must not brick config deployment.
async fn init_scanner(
    layout: &disk::Layout,
    sinks: Vec<Arc<dyn scan::StableFileSink>>,
) -> Result<(Arc<scan::Scanner>, tokio::task::JoinHandle<()>), server::ServerErr> {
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
    let (scanner, handle) = scan::Scanner::spawn(64, args)?;
    Ok((Arc::new(scanner), handle))
}

async fn init_deleter(
    layout: &disk::Layout,
) -> Result<(Arc<retention::Deleter>, tokio::task::JoinHandle<()>), server::ServerErr> {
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
    let (deleter, handle) = retention::Deleter::spawn(64, args)?;
    Ok((Arc::new(deleter), handle))
}

async fn init_uploader(
    layout: &disk::Layout,
    http_client: Arc<http::Client>,
    token_mngr: Arc<authn::TokenManager>,
    deleter: Arc<retention::Deleter>,
) -> Result<(Arc<upload::Uploader>, tokio::task::JoinHandle<()>), server::ServerErr> {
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
    let (uploader, handle) = upload::Uploader::spawn(
        64,
        executor,
        deleter,
        upload::UploaderOptions::default(),
        snapshot_file,
        |wait| tokio::time::sleep(wait),
        chrono::Utc::now,
    )?;
    Ok((Arc::new(uploader), handle))
}
