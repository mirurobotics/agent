// standard crates
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

// internal crates
use crate::actor::SpawnedActor;
use crate::app::data_uploads::init_data_uploads;
use crate::authn::{self, token_mngr::TokenFile, TokenManagerExt};
use crate::calibrations;
use crate::cooldown;
use crate::data_uploads::{
    retention::{self, DeleterExt},
    scan::{self, ScannerExt},
    upload::{self, UploaderExt},
};
use crate::deploy::{apply, fsm};
use crate::disk;
use crate::events;
use crate::filesys::{File, PathExt};
use crate::http;
use crate::server;
use crate::shutdown::record_shutdown;
use crate::sync::{self, syncer::SyncerArgs, SyncerExt};

type CalibrationActors = (
    calibrations::LatestStore,
    Arc<calibrations::Uploader>,
    [tokio::task::JoinHandle<()>; 2],
);

#[derive(Clone, Debug)]
pub struct AppState {
    pub storage: Arc<disk::Storage>,
    pub http_client: Arc<http::Client>,
    pub syncer: Arc<sync::Syncer>,
    pub scanner: Arc<scan::Scanner>,
    pub deleter: Arc<retention::Deleter>,
    pub uploader: Arc<upload::Uploader>,
    pub token_mngr: Arc<authn::TokenManager>,
    pub event_hub: events::EventHub,
    pub cal_uploader: Arc<calibrations::Uploader>,
    pub latest_cals: calibrations::LatestStore,
}

pub struct SpawnedAppState {
    pub state: AppState,
    pub workers: Pin<Box<dyn Future<Output = ()> + Send>>,
}

impl AppState {
    pub async fn init(
        layout: &disk::Layout,
        capacities: disk::Capacities,
        http_client: Arc<http::Client>,
        dpl_retry_policy: fsm::RetryPolicy,
    ) -> Result<SpawnedAppState, server::ServerErr> {
        let auth_files = setup_auth_files(layout).await?;

        let device_id = disk::resolve_device_id(layout).await?;

        let spawned = disk::Storage::init(layout, capacities, device_id).await?;
        let storage = Arc::new(spawned.storage);

        let token_mngr_actor = Self::init_token_mngr(http_client.clone(), auth_files)?;
        let token_mngr = Arc::new(token_mngr_actor.handle);

        let (event_hub, event_hub_handle) =
            events::EventHub::spawn(layout.events_log_file(), Default::default()).await?;

        let syncer_args = build_syncer_args(
            storage.clone(),
            http_client.clone(),
            token_mngr.clone(),
            dpl_retry_policy,
            event_hub.clone(),
            layout.system_metadata(),
        );
        let (syncer, syncer_handle) = sync::Syncer::spawn(64, syncer_args)?;
        let syncer = Arc::new(syncer);

        let data_uploads =
            init_data_uploads(layout, http_client.clone(), token_mngr.clone()).await?;

        let (latest_cals, cal_uploader, [latest_cals_handle, cal_uploader_handle]) =
            Self::init_calibrations(layout, http_client.clone(), token_mngr.clone()).await;

        let workers = async move {
            let handles = [
                token_mngr_actor.worker_task,
                syncer_handle,
                event_hub_handle,
                data_uploads.scanner.worker_task,
                data_uploads.deleter.worker_task,
                data_uploads.uploader.worker_task,
                cal_uploader_handle,
                latest_cals_handle,
            ];
            futures::future::join(futures::future::join_all(handles), spawned.workers).await;
        };

        Ok(SpawnedAppState {
            state: AppState {
                storage,
                http_client,
                syncer,
                scanner: data_uploads.scanner.handle,
                deleter: data_uploads.deleter.handle,
                uploader: data_uploads.uploader.handle,
                token_mngr,
                event_hub,
                cal_uploader,
                latest_cals,
            },
            workers: Box::pin(workers),
        })
    }

    fn init_token_mngr(
        http_client: Arc<http::Client>,
        auth_files: AuthFiles,
    ) -> Result<SpawnedActor<authn::TokenManager>, server::ServerErr> {
        Ok(authn::TokenManager::spawn(
            64,
            http_client,
            auth_files.token,
            auth_files.private_key,
            auth_files.public_key,
        )?)
    }

    async fn init_calibrations(
        layout: &disk::Layout,
        http_client: Arc<http::Client>,
        token_mngr: Arc<authn::TokenManager>,
    ) -> CalibrationActors {
        let (latest_cals, latest_cals_handle) = Self::init_latest_cals(layout);
        let (cal_uploader, cal_uploader_handle) =
            Self::init_cal_uploader(layout, http_client, token_mngr, latest_cals.clone()).await;
        (
            latest_cals,
            cal_uploader,
            [latest_cals_handle, cal_uploader_handle],
        )
    }

    fn init_latest_cals(
        layout: &disk::Layout,
    ) -> (calibrations::LatestStore, tokio::task::JoinHandle<()>) {
        calibrations::LatestStore::spawn(
            64,
            layout.calibrations().latest(),
            calibrations::latest::DEFAULT_CAPACITY,
        )
    }

    // Report files a previous boot queued are kept for the next boot that opens the queue file.
    async fn init_cal_uploader(
        layout: &disk::Layout,
        http_client: Arc<http::Client>,
        token_mngr: Arc<authn::TokenManager>,
        latest: calibrations::LatestStore,
    ) -> (Arc<calibrations::Uploader>, tokio::task::JoinHandle<()>) {
        let layout = layout.calibrations();
        let snapshot_file = match calibrations::QueueSnapshotFile::new_with_default(
            layout.queue(),
            Default::default(),
        )
        .await
        {
            Ok(file) => Some(file),
            Err(err) => {
                tracing::error!(
                    "failed to initialize calibration queue snapshot file; calibrations will run without persistence: {err}"
                );
                None
            }
        };

        let args = calibrations::UploaderArgs {
            snapshot_file,
            reports: layout.reports(),
            latest,
            sender: Arc::new(calibrations::HttpSender::new(http_client, token_mngr)),
            options: calibrations::UploaderOptions::default(),
            sleep_fn: tokio::time::sleep,
            now_fn: chrono::Utc::now,
        };
        let (cal_uploader, handle) = calibrations::Uploader::spawn(64, args);
        (Arc::new(cal_uploader), handle)
    }

    pub async fn shutdown(&self) -> Result<(), server::ServerErr> {
        let mut first_err: Option<server::ServerErr> = None;

        // lint:allow(funccomment) — each actor but the scanner stops before the ones it uses
        record_shutdown(
            &mut first_err,
            "calibration uploader",
            self.cal_uploader.shutdown().await,
        );

        record_shutdown(
            &mut first_err,
            "latest calibrations store",
            self.latest_cals.shutdown().await,
        );

        record_shutdown(&mut first_err, "uploader", self.uploader.shutdown().await);

        record_shutdown(&mut first_err, "deleter", self.deleter.shutdown().await);

        record_shutdown(&mut first_err, "scanner", self.scanner.shutdown().await);

        record_shutdown(&mut first_err, "syncer", self.syncer.shutdown().await);

        record_shutdown(&mut first_err, "event hub", self.event_hub.shutdown().await);

        record_shutdown(&mut first_err, "storage", self.storage.shutdown().await);

        record_shutdown(
            &mut first_err,
            "token manager",
            self.token_mngr.shutdown().await,
        );

        match first_err {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }
}

struct AuthFiles {
    token: TokenFile,
    private_key: File,
    public_key: File,
}

async fn setup_auth_files(layout: &disk::Layout) -> Result<AuthFiles, server::ServerErr> {
    let auth_dir = layout.auth();
    let private_key = auth_dir.private_key();
    private_key.assert_exists()?;
    let public_key = auth_dir.public_key();
    public_key.assert_exists()?;

    let token = TokenFile::new_with_default(auth_dir.token(), authn::Token::default()).await?;

    Ok(AuthFiles {
        token,
        private_key,
        public_key,
    })
}

fn build_syncer_args(
    storage: Arc<disk::Storage>,
    http_client: Arc<http::Client>,
    token_mngr: Arc<authn::TokenManager>,
    dpl_retry_policy: fsm::RetryPolicy,
    event_hub: events::EventHub,
    sys_metadata_cache: File,
) -> SyncerArgs<http::Client, authn::TokenManager> {
    SyncerArgs {
        storage,
        http_client,
        token_mngr,
        deploy_opts: apply::DeployOpts {
            retry_policy: dpl_retry_policy,
        },
        backoff: cooldown::Backoff {
            base_secs: 1,
            growth_factor: 2,
            max_secs: 12 * 60 * 60,
        },
        event_hub,
        sys_metadata_cache,
    }
}
