// internal crates
use crate::models::system_metadata::*;

#[test]
fn map_os_maps_supported_families() {
    assert_eq!(map_os("linux"), Some(backend_client::Os::OS_LINUX));
    assert_eq!(map_os("windows"), Some(backend_client::Os::OS_WINDOWS));
}

#[test]
fn map_os_returns_none_for_unsupported() {
    assert_eq!(map_os("macos"), None);
    assert_eq!(map_os("freebsd"), None);
    assert_eq!(map_os(""), None);
}

#[test]
fn map_arch_maps_supported_architectures() {
    assert_eq!(map_arch("x86_64"), Some(backend_client::Arch::ARCH_X86_64));
    assert_eq!(
        map_arch("aarch64"),
        Some(backend_client::Arch::ARCH_AARCH64)
    );
}

#[test]
fn map_arch_returns_none_for_unsupported() {
    assert_eq!(map_arch("arm"), None);
    assert_eq!(map_arch("x86"), None);
    assert_eq!(map_arch(""), None);
}

#[test]
fn build_populates_all_fields_from_known_inputs() {
    let meta = build_system_metadata(
        "linux",
        "x86_64",
        "robot-1.local".to_string(),
        "Ubuntu 22.04".to_string(),
        "5.15.0-91-generic".to_string(),
    );

    assert_eq!(
        meta,
        SystemMetadata {
            os: Some(backend_client::Os::OS_LINUX),
            arch: Some(backend_client::Arch::ARCH_X86_64),
            hostname: Some("robot-1.local".to_string()),
            os_version: Some("Ubuntu 22.04".to_string()),
            kernel_version: Some("5.15.0-91-generic".to_string()),
        }
    );
}

#[test]
fn build_omits_unsupported_and_blank_fields() {
    let meta = build_system_metadata(
        "macos",
        "arm",
        String::new(),
        "   ".to_string(),
        String::new(),
    );

    assert_eq!(meta, SystemMetadata::default());
}

#[test]
fn system_metadata_reads_host_os_and_arch() {
    let meta = system_metadata();

    assert_eq!(meta.os, map_os(std::env::consts::OS));
    assert_eq!(meta.arch, map_arch(std::env::consts::ARCH));
}

#[test]
fn to_update_request_maps_all_but_agent_version() {
    let meta = SystemMetadata {
        os: Some(backend_client::Os::OS_LINUX),
        arch: Some(backend_client::Arch::ARCH_X86_64),
        hostname: Some("robot-1.local".to_string()),
        os_version: Some("Ubuntu 22.04".to_string()),
        kernel_version: Some("5.15.0-91-generic".to_string()),
    };

    let request = meta.to_update_request();

    assert_eq!(
        request,
        backend_client::UpdateDeviceFromAgentRequest {
            agent_version: None,
            os: Some(backend_client::Os::OS_LINUX),
            hostname: Some("robot-1.local".to_string()),
            arch: Some(backend_client::Arch::ARCH_X86_64),
            os_version: Some("Ubuntu 22.04".to_string()),
            kernel_version: Some("5.15.0-91-generic".to_string()),
        }
    );
}
