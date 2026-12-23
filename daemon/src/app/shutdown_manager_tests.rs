// internal crates
use crate::app::shutdown_manager::*;

#[path = "shutdown_manager_errors_tests.rs"]
mod errors;

#[path = "shutdown_manager_register_tests.rs"]
mod register;

pub(in crate::app) fn new_shutdown_manager() -> ShutdownManager {
    let (shutdown_tx, _) = broadcast::channel(1);
    ShutdownManager::new(shutdown_tx, LifecycleOptions::default())
}

pub(in crate::app) fn spawn_immediate_handle() -> tokio::task::JoinHandle<()> {
    tokio::spawn(async {})
}

pub(in crate::app) fn spawn_panicking_handle() -> tokio::task::JoinHandle<()> {
    tokio::spawn(async { panic!("boom") })
}
