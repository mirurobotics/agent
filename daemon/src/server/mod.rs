// internal crates
use crate::filesys;

pub mod auth;
pub mod errors;
pub mod request;
pub mod response;
pub mod routes;
pub mod sse;
pub mod state;
pub mod tcp;
#[cfg(unix)]
pub mod unix;
pub mod v02;
pub mod v03;

pub use self::errors::ServerErr;
pub use self::state::State;

/// On for Windows, where TCP is the only transport; elsewhere the Unix socket restricts access.
pub const DEFAULT_ENABLE_TCP_SERVER: bool = cfg!(windows);

/// Off on Windows, which has no Unix socket.
pub const DEFAULT_ENABLE_SOCKET_SERVER: bool = cfg!(unix);

/// "MIRU" on a phone keypad.
pub const DEFAULT_TCP_PORT: u16 = 6478;

#[derive(Debug)]
pub struct Options {
    /// Unix socket path (unix only).
    pub socket_file: filesys::File,
    /// `0` lets the OS assign a free port.
    pub tcp_port: u16,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            socket_file: filesys::File::new("/run/miru/miru.sock"),
            tcp_port: DEFAULT_TCP_PORT,
        }
    }
}
