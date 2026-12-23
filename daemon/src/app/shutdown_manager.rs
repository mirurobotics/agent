// standard crates
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

// internal crates
use crate::app::{
    join_handles::{join_worker, shutdown_server},
    options::LifecycleOptions,
    state::AppState,
};
use crate::disk;
use crate::filesys;
use crate::server::errors::{ServerErr, ShutdownMngrDuplicateArgErr};
use crate::shutdown::record_shutdown;
use crate::trace;

// external crates
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tracing::{error, info};

pub(super) struct AppStateShutdownParams {
    state: Arc<AppState>,
    state_handle: Pin<Box<dyn Future<Output = ()> + Send>>,
}

pub(super) struct ShutdownManager {
    // shutdown transmitter
    shutdown_tx: broadcast::Sender<()>,
    lifecycle_options: LifecycleOptions,

    // server components requiring shutdown
    pub(super) app_state: Option<AppStateShutdownParams>,
    pub(super) socket_server_handle: Option<JoinHandle<Result<(), ServerErr>>>,
    pub(super) tcp_server_handle: Option<JoinHandle<Result<(), ServerErr>>>,
    // removed once the tcp server stops, so clients see it is no longer served
    pub(super) tcp_discovery_file: Option<filesys::File>,
    pub(super) poller_worker_handle: Option<JoinHandle<()>>,
    pub(super) mqtt_worker_handle: Option<JoinHandle<()>>,
    pub(super) token_refresh_worker_handle: Option<JoinHandle<()>>,
    pub(super) scan_worker_handle: Option<JoinHandle<()>>,
    pub(super) sync_scan_bridge_worker_handle: Option<JoinHandle<()>>,
    pub(super) delete_worker_handle: Option<JoinHandle<()>>,
    pub(super) calibrations_pull_handle: Option<JoinHandle<()>>,
}

impl ShutdownManager {
    pub(super) fn new(
        shutdown_tx: broadcast::Sender<()>,
        lifecycle_options: LifecycleOptions,
    ) -> Self {
        Self {
            shutdown_tx,
            lifecycle_options,
            app_state: None,
            socket_server_handle: None,
            tcp_server_handle: None,
            tcp_discovery_file: None,
            poller_worker_handle: None,
            mqtt_worker_handle: None,
            token_refresh_worker_handle: None,
            scan_worker_handle: None,
            sync_scan_bridge_worker_handle: None,
            delete_worker_handle: None,
            calibrations_pull_handle: None,
        }
    }

    pub(super) fn with_app_state(
        &mut self,
        state: Arc<AppState>,
        state_handle: Pin<Box<dyn Future<Output = ()> + Send>>,
    ) -> Result<(), ServerErr> {
        if self.app_state.is_some() {
            return Err(ServerErr::ShutdownMngrDuplicateArgErr(
                ShutdownMngrDuplicateArgErr {
                    arg_name: "app_state".to_string(),
                    trace: trace!(),
                },
            ));
        }
        self.app_state = Some(AppStateShutdownParams {
            state,
            state_handle,
        });
        Ok(())
    }

    pub(super) fn register_handle<Accessor>(
        &mut self,
        slot_for: Accessor,
        handle_name: &str,
        handle: JoinHandle<()>,
    ) -> Result<(), ServerErr>
    where
        Accessor: FnOnce(&mut Self) -> &mut Option<JoinHandle<()>>,
    {
        let slot = slot_for(self);
        if slot.is_some() {
            return Err(ServerErr::ShutdownMngrDuplicateArgErr(
                ShutdownMngrDuplicateArgErr {
                    arg_name: handle_name.to_string(),
                    trace: trace!(),
                },
            ));
        }
        *slot = Some(handle);
        Ok(())
    }

    #[cfg_attr(not(unix), allow(dead_code))]
    pub(super) fn with_socket_server_handle(
        &mut self,
        handle: JoinHandle<Result<(), ServerErr>>,
    ) -> Result<(), ServerErr> {
        Self::set_server_handle(&mut self.socket_server_handle, "server_handle", handle)
    }

    pub(super) fn with_tcp_server_handle(
        &mut self,
        handle: JoinHandle<Result<(), ServerErr>>,
        discovery_file: filesys::File,
    ) -> Result<(), ServerErr> {
        Self::set_server_handle(&mut self.tcp_server_handle, "tcp_server_handle", handle)?;
        self.tcp_discovery_file = Some(discovery_file);
        Ok(())
    }

    fn set_server_handle(
        slot: &mut Option<JoinHandle<Result<(), ServerErr>>>,
        handle_name: &str,
        handle: JoinHandle<Result<(), ServerErr>>,
    ) -> Result<(), ServerErr> {
        if slot.is_some() {
            return Err(ServerErr::ShutdownMngrDuplicateArgErr(
                ShutdownMngrDuplicateArgErr {
                    arg_name: handle_name.to_string(),
                    trace: trace!(),
                },
            ));
        }
        *slot = Some(handle);
        Ok(())
    }

    pub(super) async fn shutdown(&mut self) -> Result<(), ServerErr> {
        let _ = self.shutdown_tx.send(());

        match tokio::time::timeout(
            self.lifecycle_options.max_shutdown_delay,
            self.shutdown_impl(),
        )
        .await
        {
            Ok(result) => result,
            Err(_) => {
                error!(
                    "Shutdown timed out after {:?}, forcing shutdown...",
                    self.lifecycle_options.max_shutdown_delay
                );
                std::process::exit(1);
            }
        }
    }

    pub(super) async fn shutdown_impl(&mut self) -> Result<(), ServerErr> {
        info!("Shutting down miru daemon...");

        let mut first_err: Option<ServerErr> = None;

        self.join_workers_before_servers(&mut first_err).await;
        self.shutdown_servers(&mut first_err).await;
        self.join_workers_after_servers(&mut first_err).await;

        self.shutdown_app_state(&mut first_err).await;

        match first_err {
            Some(err) => Err(err),
            None => {
                info!("Program shutdown complete");
                Ok(())
            }
        }
    }

    async fn join_workers_before_servers(&mut self, first_err: &mut Option<ServerErr>) {
        join_worker(
            self.token_refresh_worker_handle.take(),
            "token refresh",
            first_err,
        )
        .await;

        join_worker(self.poller_worker_handle.take(), "poller", first_err).await;

        join_worker(self.mqtt_worker_handle.take(), "MQTT", first_err).await;
    }

    async fn shutdown_servers(&mut self, first_err: &mut Option<ServerErr>) {
        let socket_handle = self.socket_server_handle.take();
        shutdown_server(socket_handle, "socket", first_err).await;
        let tcp_handle = self.tcp_server_handle.take();
        shutdown_server(tcp_handle, "tcp", first_err).await;
        if let Some(file) = self.tcp_discovery_file.take() {
            if let Err(err) = disk::device_api::remove(&file).await {
                tracing::warn!("Failed to remove discovery file: {err}");
            }
        }
    }

    async fn join_workers_after_servers(&mut self, first_err: &mut Option<ServerErr>) {
        join_worker(self.scan_worker_handle.take(), "scan driver", first_err).await;

        join_worker(
            self.sync_scan_bridge_worker_handle.take(),
            "sync-scan bridge",
            first_err,
        )
        .await;

        join_worker(self.delete_worker_handle.take(), "delete driver", first_err).await;

        let pull_handle = self.calibrations_pull_handle.take();
        join_worker(pull_handle, "calibrations pull", first_err).await;
    }

    async fn shutdown_app_state(&mut self, first_err: &mut Option<ServerErr>) {
        let Some(app_state) = self.app_state.take() else {
            info!("App state not found, skipping app state shutdown...");
            return;
        };

        record_shutdown(first_err, "app state", app_state.state.shutdown().await);
        app_state.state_handle.await;
    }
}

#[cfg(test)]
#[path = "shutdown_manager_tests.rs"]
pub(super) mod tests;
