// internal crates
use crate::provisioning::errors::*;

mod from_conversions {
    use super::*;
    use crate::test_utils::http_client::app_err;

    #[test]
    fn from_crypt_err() {
        let err = crypt::CryptErr::InvalidJWTErr(crate::crypt::errors::InvalidJWTErr {
            msg: "test".to_string(),
            trace: crate::trace!(),
        });
        let install_err = ProvisionErr::from(err);
        assert!(matches!(install_err, ProvisionErr::CryptErr(_)));
    }

    #[test]
    fn from_filesys_err() {
        let err =
            filesys::FileSysErr::InvalidDirNameErr(crate::filesys::errors::InvalidDirNameErr {
                name: "test".to_string(),
                trace: crate::trace!(),
            });
        let install_err = ProvisionErr::from(err);
        assert!(matches!(install_err, ProvisionErr::FileSysErr(_)));
    }

    #[test]
    fn from_http_err() {
        let err = app_err();
        let install_err = ProvisionErr::from(err);
        assert!(matches!(install_err, ProvisionErr::HTTPErr(_)));
    }

    #[test]
    fn from_storage_err() {
        let err = DiskErr::DeviceNotActivatedErr(crate::disk::DeviceNotActivatedErr {
            msg: "test".to_string(),
            trace: crate::trace!(),
        });
        let install_err = ProvisionErr::from(err);
        assert!(matches!(install_err, ProvisionErr::DiskErr(_)));
    }

    #[test]
    fn from_logs_err() {
        let err = logs::LogsErr::ReloadFailed("test".to_string());
        let install_err = ProvisionErr::from(err);
        assert!(matches!(install_err, ProvisionErr::LogsErr(_)));
    }
}
