// internal crates
use crate::models::status::impl_status_enum;
use backend_api::models as backend_client;

// external crates
use serde::Serialize;
use tracing::warn;

// ======================================= OS ======================================= //
// No `Default`: the only sensible fallback is `Os::HOST`, which the macro and the
// release and file rule deserializers use directly.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Os {
    Linux,
    Windows,
}

impl_status_enum!(
    enum Os,
    default: HOST,
    label: "os",
    log: warn,
    backend_type: backend_client::Os,
    unknown_backend: backend_client::Os::OsUnknown,
    mappings: [
        Linux => "linux" => backend_client::Os::OS_LINUX,
        Windows => "windows" => backend_client::Os::OS_WINDOWS,
    ]
);

impl Os {
    /// The fallback for an unreadable `os`, since every release the agent caches is for this OS.
    pub const HOST: Os = if cfg!(windows) {
        Os::Windows
    } else {
        Os::Linux
    };
}
