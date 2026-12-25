// internal crates
use crate::test_utils::filesys::abs_path;
use crate::trace;
use crate::workers::sync_scan_bridge::*;

// A DiskErr::CacheErr maps onto ScanErr::CacheErr.
#[test]
fn disk_cache_err_maps_to_scan_cache_err() {
    let err = disk::DiskErr::CacheErr(crate::cache::CacheErr::CacheElementNotFound(
        crate::cache::errors::CacheElementNotFound {
            msg: "missing".to_string(),
            trace: trace!(),
        },
    ));
    assert!(matches!(disk_err_to_scan_err(err), ScanErr::CacheErr(_)));
}

// A DiskErr::FileSysErr maps onto ScanErr::FileSysErr.
#[test]
fn disk_filesys_err_maps_to_scan_filesys_err() {
    let err = disk::DiskErr::FileSysErr(crate::filesys::FileSysErr::PathDoesNotExistErr(
        crate::filesys::errors::PathDoesNotExistErr {
            path: abs_path("nope"),
            trace: trace!(),
        },
    ));
    assert!(matches!(disk_err_to_scan_err(err), ScanErr::FileSysErr(_)));
}

// Any other DiskErr variant surfaces as an internal error (unexpected here).
#[test]
fn other_disk_err_maps_to_internal_error() {
    let err = disk::DiskErr::DeviceNotActivatedErr(crate::disk::DeviceNotActivatedErr {
        msg: "not activated".to_string(),
        trace: trace!(),
    });
    assert!(matches!(
        disk_err_to_scan_err(err),
        ScanErr::InternalError(_)
    ));
}
