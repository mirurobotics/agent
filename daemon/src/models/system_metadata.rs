// internal crates
use crate::telemetry;
use backend_api::models as backend_client;

// external crates
use serde::{Deserialize, Serialize};

/// A field that can't be determined is `None`, so it is omitted from the request body.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemMetadata {
    pub os: Option<backend_client::Os>,
    pub arch: Option<backend_client::Arch>,
    pub hostname: Option<String>,
    pub os_version: Option<String>,
    pub kernel_version: Option<String>,
}

impl SystemMetadata {
    /// Leaves `agent_version` as `None`: this request never sets the running version.
    pub fn to_update_request(&self) -> backend_client::UpdateDeviceFromAgentRequest {
        backend_client::UpdateDeviceFromAgentRequest {
            agent_version: None,
            os: self.os,
            hostname: self.hostname.clone(),
            arch: self.arch,
            os_version: self.os_version.clone(),
            kernel_version: self.kernel_version.clone(),
        }
    }
}

pub fn system_metadata() -> SystemMetadata {
    build_system_metadata(
        std::env::consts::OS,
        std::env::consts::ARCH,
        telemetry::SystemInfo::host_name(),
        telemetry::SystemInfo::os(),
        telemetry::SystemInfo::kernel_version(),
    )
}

fn build_system_metadata(
    os_name: &str,
    arch: &str,
    hostname: String,
    os_version: String,
    kernel_version: String,
) -> SystemMetadata {
    SystemMetadata {
        os: map_os(os_name),
        arch: map_arch(arch),
        hostname: non_empty(hostname),
        os_version: non_empty(os_version),
        kernel_version: non_empty(kernel_version),
    }
}

// An unknown OS or architecture is left out, so provisioning never fails on it.
fn map_os(os_name: &str) -> Option<backend_client::Os> {
    match os_name {
        "linux" => Some(backend_client::Os::OS_LINUX),
        "windows" => Some(backend_client::Os::OS_WINDOWS),
        _ => None,
    }
}

fn map_arch(arch: &str) -> Option<backend_client::Arch> {
    match arch {
        "x86_64" => Some(backend_client::Arch::ARCH_X86_64),
        "aarch64" => Some(backend_client::Arch::ARCH_AARCH64),
        _ => None,
    }
}

fn non_empty(text: String) -> Option<String> {
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

#[cfg(test)]
#[path = "system_metadata_tests.rs"]
mod tests;
