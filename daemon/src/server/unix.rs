// standard crates
use std::env;
use std::future::Future;
use std::os::fd::{FromRawFd, OwnedFd, RawFd};
use std::sync::Arc;

// internal crates
use crate::filesys::{self, files, PathExt};
use crate::server::{
    errors::{BindUnixSocketErr, RunAxumServerErr, ServerErr},
    routes, State,
};
use crate::trace;

// external crates
use tokio::net::UnixListener;
use tokio::task::JoinHandle;

const FIRST_SYSTEMD_FD: RawFd = 3;

pub(crate) async fn serve(
    socket_file: &filesys::File,
    state: Arc<State>,
    shutdown_signal: impl Future<Output = ()> + Send + 'static,
) -> Result<JoinHandle<Result<(), ServerErr>>, ServerErr> {
    let app = routes::router(state);

    // SAFETY: fd=3 was handed to us by systemd
    let systemd_socket = has_systemd_socket(socket_file, env::var("LISTEN_FDS").ok())?
        .then(|| unsafe { OwnedFd::from_raw_fd(FIRST_SYSTEMD_FD) });
    let listener = acquire_unix_socket_listener(socket_file, systemd_socket).await?;

    let server_handle = tokio::task::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown_signal)
            .await
            .map_err(|err| {
                ServerErr::RunAxumServerErr(RunAxumServerErr {
                    source: err,
                    trace: trace!(),
                })
            })
    });

    Ok(server_handle)
}

fn has_systemd_socket(
    socket_file: &filesys::File,
    listen_fds: Option<String>,
) -> Result<bool, ServerErr> {
    let num_fds = listen_fds
        .map_or(Ok(0), |listen_fds| listen_fds.parse::<u32>())
        .map_err(|err| {
            ServerErr::BindUnixSocketErr(BindUnixSocketErr {
                socket_file: socket_file.clone(),
                source: std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("Failed to parse LISTEN_FDS: {err}"),
                ),
                trace: trace!(),
            })
        })?;
    Ok(num_fds >= 1)
}

async fn acquire_unix_socket_listener(
    socket_file: &filesys::File,
    systemd_socket: Option<OwnedFd>,
) -> Result<UnixListener, ServerErr> {
    let Some(systemd_socket) = systemd_socket else {
        return create_unix_socket_listener(socket_file).await;
    };
    adopt_listener(systemd_socket).map_err(|err| {
        ServerErr::BindUnixSocketErr(BindUnixSocketErr {
            socket_file: socket_file.clone(),
            source: err,
            trace: trace!(),
        })
    })
}

fn adopt_listener(socket: OwnedFd) -> std::io::Result<UnixListener> {
    let std_listener = std::os::unix::net::UnixListener::from(socket);
    std_listener.set_nonblocking(true)?;
    UnixListener::from_std(std_listener)
}

async fn create_unix_socket_listener(
    socket_file: &filesys::File,
) -> Result<UnixListener, ServerErr> {
    files::delete(socket_file).await?;
    let socket_path = socket_file.path();
    tokio::net::UnixListener::bind(socket_path).map_err(|err| {
        ServerErr::BindUnixSocketErr(BindUnixSocketErr {
            socket_file: socket_file.clone(),
            source: err,
            trace: trace!(),
        })
    })
}

#[cfg(test)]
#[path = "unix_tests.rs"]
mod tests;
