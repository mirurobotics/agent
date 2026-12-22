// internal crates
use crate::cache;
use crate::calibrations::CalibrationsErr;
use crate::disk::DiskErr;
use crate::errors::{Code, HTTPCode, Trace};
use crate::events;
use crate::filesys;
use crate::http;
use crate::models;
use crate::sync;

#[derive(Debug, thiserror::Error)]
#[error(
    "release '{release_id}' did not have file_rules expansion (backend did not expand file_rules)"
)]
pub struct FileRulesNotExpandedErr {
    pub release_id: String,
}

impl crate::errors::Error for FileRulesNotExpandedErr {}

/// An invalidation's reason is blank or longer than the control plane
/// accepts: 422 `invalid_request`.
#[derive(Debug, thiserror::Error)]
#[error("an invalidation reason must not be blank or over {max_chars} characters")]
pub struct InvalidReasonErr {
    pub max_chars: usize,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for InvalidReasonErr {
    fn code(&self) -> Code {
        Code::InvalidRequest
    }

    fn http_status(&self) -> HTTPCode {
        HTTPCode::UNPROCESSABLE_ENTITY
    }
}

/// The component has no latest calibration, or `report_id` is not its latest:
/// 404 `resource_not_found`.
#[derive(Debug, thiserror::Error)]
#[error("no latest calibration of {component} matches")]
pub struct LatestCalibrationNotFoundErr {
    pub component: String,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for LatestCalibrationNotFoundErr {
    fn code(&self) -> Code {
        Code::ResourceNotFound
    }

    fn http_status(&self) -> HTTPCode {
        HTTPCode::NOT_FOUND
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ServiceErr {
    #[error(transparent)]
    CacheErr(cache::CacheErr),
    #[error(transparent)]
    FileSysErr(filesys::FileSysErr),
    #[error(transparent)]
    ModelsErr(models::ModelsErr),
    #[error(transparent)]
    DiskErr(DiskErr),
    #[error(transparent)]
    HTTPErr(http::HTTPErr),
    #[error(transparent)]
    EventsErr(events::errors::EventsErr),
    #[error(transparent)]
    SyncErr(sync::SyncErr),
    #[error(transparent)]
    FileRulesNotExpanded(FileRulesNotExpandedErr),
    #[error(transparent)]
    CalibrationsErr(CalibrationsErr),
    #[error(transparent)]
    InvalidReasonErr(InvalidReasonErr),
    #[error(transparent)]
    LatestCalibrationNotFoundErr(LatestCalibrationNotFoundErr),
}

impl From<cache::CacheErr> for ServiceErr {
    fn from(err: cache::CacheErr) -> Self {
        Self::CacheErr(err)
    }
}

impl From<filesys::FileSysErr> for ServiceErr {
    fn from(err: filesys::FileSysErr) -> Self {
        Self::FileSysErr(err)
    }
}

impl From<models::ModelsErr> for ServiceErr {
    fn from(err: models::ModelsErr) -> Self {
        Self::ModelsErr(err)
    }
}

impl From<DiskErr> for ServiceErr {
    fn from(err: DiskErr) -> Self {
        Self::DiskErr(err)
    }
}

impl From<http::HTTPErr> for ServiceErr {
    fn from(err: http::HTTPErr) -> Self {
        Self::HTTPErr(err)
    }
}

impl From<events::errors::EventsErr> for ServiceErr {
    fn from(err: events::errors::EventsErr) -> Self {
        Self::EventsErr(err)
    }
}

impl From<sync::SyncErr> for ServiceErr {
    fn from(err: sync::SyncErr) -> Self {
        Self::SyncErr(err)
    }
}

impl From<FileRulesNotExpandedErr> for ServiceErr {
    fn from(err: FileRulesNotExpandedErr) -> Self {
        Self::FileRulesNotExpanded(err)
    }
}

impl From<CalibrationsErr> for ServiceErr {
    fn from(err: CalibrationsErr) -> Self {
        Self::CalibrationsErr(err)
    }
}

impl From<InvalidReasonErr> for ServiceErr {
    fn from(err: InvalidReasonErr) -> Self {
        Self::InvalidReasonErr(err)
    }
}

impl From<LatestCalibrationNotFoundErr> for ServiceErr {
    fn from(err: LatestCalibrationNotFoundErr) -> Self {
        Self::LatestCalibrationNotFoundErr(err)
    }
}

crate::impl_error!(ServiceErr {
    CacheErr,
    EventsErr,
    FileSysErr,
    ModelsErr,
    DiskErr,
    HTTPErr,
    SyncErr,
    FileRulesNotExpanded,
    CalibrationsErr,
    InvalidReasonErr,
    LatestCalibrationNotFoundErr,
});
