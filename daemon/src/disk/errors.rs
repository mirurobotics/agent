// internal crates
use crate::cache;
use crate::crypt;
use crate::errors::Trace;
use crate::filesys;

#[derive(Debug, thiserror::Error)]
#[error("device is not activated: {msg}")]
pub struct DeviceNotActivatedErr {
    pub msg: String,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for DeviceNotActivatedErr {}

#[derive(Debug, thiserror::Error)]
#[error("failed to join handle: {source}")]
pub struct JoinHandleErr {
    #[source]
    pub source: Box<dyn std::error::Error + Send + Sync>,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for JoinHandleErr {}

#[derive(Debug, thiserror::Error)]
pub struct ResolveDeviceIDErr {
    pub device_file_err: Box<filesys::FileSysErr>,
    pub jwt_err: Box<crypt::CryptErr>,
    pub trace: Box<Trace>,
}

impl std::fmt::Display for ResolveDeviceIDErr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "unable to determine device id from the device file or the token on file: device file error: {}, jwt error: {}",
            self.device_file_err, self.jwt_err
        )
    }
}

impl crate::errors::Error for ResolveDeviceIDErr {}

#[derive(Debug, thiserror::Error)]
pub enum DiskErr {
    #[error(transparent)]
    DeviceNotActivatedErr(DeviceNotActivatedErr),
    #[error(transparent)]
    CacheErr(cache::CacheErr),
    #[error(transparent)]
    CryptErr(crypt::CryptErr),
    #[error(transparent)]
    FileSysErr(filesys::FileSysErr),
    #[error(transparent)]
    JoinHandleErr(JoinHandleErr),
    #[error(transparent)]
    ResolveDeviceIDErr(Box<ResolveDeviceIDErr>),
}

impl From<cache::CacheErr> for DiskErr {
    fn from(err: cache::CacheErr) -> Self {
        Self::CacheErr(err)
    }
}

impl From<crypt::CryptErr> for DiskErr {
    fn from(err: crypt::CryptErr) -> Self {
        Self::CryptErr(err)
    }
}

impl From<filesys::FileSysErr> for DiskErr {
    fn from(err: filesys::FileSysErr) -> Self {
        Self::FileSysErr(err)
    }
}

crate::impl_error!(DiskErr {
    DeviceNotActivatedErr,
    CacheErr,
    CryptErr,
    FileSysErr,
    JoinHandleErr,
    ResolveDeviceIDErr,
});
