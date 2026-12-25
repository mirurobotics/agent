// internal crates
use crate::crypt;
use crate::disk::DiskErr;
use crate::errors::Trace;
use crate::filesys;
use crate::http;
use crate::logs;

#[derive(Debug, thiserror::Error)]
#[error("missing environment variable: {name}")]
pub struct MissingEnvVarErr {
    pub name: String,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for MissingEnvVarErr {}

#[derive(Debug, thiserror::Error)]
#[error(
    "this machine is already provisioned as device '{device_name}'\n\nTo attach it to a different device, run `miru-agent reprovision`. To provision it as a new device, uninstall the daemon and delete its data first"
)]
pub struct AlreadyProvisionedErr {
    pub device_name: String,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for AlreadyProvisionedErr {}

#[derive(Debug, thiserror::Error)]
pub enum ProvisionErr {
    #[error(transparent)]
    MissingEnvVarErr(MissingEnvVarErr),
    #[error(transparent)]
    AlreadyProvisionedErr(AlreadyProvisionedErr),
    #[error(transparent)]
    CryptErr(crypt::CryptErr),
    #[error(transparent)]
    FileSysErr(filesys::FileSysErr),
    #[error(transparent)]
    HTTPErr(http::HTTPErr),
    #[error(transparent)]
    LogsErr(logs::LogsErr),
    #[error(transparent)]
    DiskErr(DiskErr),
}

impl From<crypt::CryptErr> for ProvisionErr {
    fn from(err: crypt::CryptErr) -> Self {
        Self::CryptErr(err)
    }
}

impl From<filesys::FileSysErr> for ProvisionErr {
    fn from(err: filesys::FileSysErr) -> Self {
        Self::FileSysErr(err)
    }
}

impl From<http::HTTPErr> for ProvisionErr {
    fn from(err: http::HTTPErr) -> Self {
        Self::HTTPErr(err)
    }
}

impl From<logs::LogsErr> for ProvisionErr {
    fn from(err: logs::LogsErr) -> Self {
        Self::LogsErr(err)
    }
}

impl From<DiskErr> for ProvisionErr {
    fn from(err: DiskErr) -> Self {
        Self::DiskErr(err)
    }
}

crate::impl_error!(ProvisionErr {
    MissingEnvVarErr,
    AlreadyProvisionedErr,
    CryptErr,
    FileSysErr,
    HTTPErr,
    LogsErr,
    DiskErr,
});

#[cfg(test)]
#[path = "errors_tests.rs"]
mod tests;
