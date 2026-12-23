// internal crates
use crate::server::errors::{JoinHandleErr, ServerErr};
use crate::shutdown::record_shutdown;
use crate::trace;

// external crates
use tokio::task::JoinHandle;
use tracing::info;

pub(super) async fn shutdown_server(
    handle: Option<JoinHandle<Result<(), ServerErr>>>,
    name: &str,
    first_err: &mut Option<ServerErr>,
) {
    let Some(handle) = handle else {
        info!("{name} server handle not found, skipping {name} server shutdown...");
        return;
    };

    let result = handle.await.map_err(join_err).and_then(|result| result);
    record_shutdown(first_err, &format!("{name} server"), result);
}

pub(super) async fn join_worker(
    handle: Option<JoinHandle<()>>,
    name: &str,
    first_err: &mut Option<ServerErr>,
) {
    let Some(handle) = handle else {
        info!("{name} worker handle not found, skipping {name} worker shutdown...");
        return;
    };

    let result = handle.await.map_err(join_err);
    record_shutdown(first_err, &format!("{name} worker"), result);
}

fn join_err(err: tokio::task::JoinError) -> ServerErr {
    ServerErr::JoinHandleErr(JoinHandleErr {
        source: Box::new(err),
        trace: trace!(),
    })
}
