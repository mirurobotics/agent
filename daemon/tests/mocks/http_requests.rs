#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    ProvisionDevice,
    ReprovisionDevice,
    IssueDeviceToken,
    UpdateDevice,
    GetDevice,
    ListDeployments,
    GetDeployment,
    UpdateDeployment,
    GetConfigInstanceContent,
    GetRelease,
    GetGitCommit,
    GetFileRule,
    CreateUpload,
    VendUploadCredentials,
    ConfirmUpload,
    CreateCalibration,
    ListLatestCalibrations,
    GetCalibrationContent,
    InvalidateCalibration,
}

impl Call {
    // lint:allow(funclen) — route table; one arm per endpoint
    pub fn from_route(method: &reqwest::Method, path: &str) -> Self {
        match (method.as_str(), path) {
            ("POST", "/devices/provision") => Self::ProvisionDevice,
            ("POST", "/devices/reprovision") => Self::ReprovisionDevice,
            ("POST", _) if path.ends_with("/devices/token") => Self::IssueDeviceToken,
            ("PATCH", _) if path.starts_with("/devices/") => Self::UpdateDevice,
            ("GET", "/device") => Self::GetDevice,
            ("GET", "/deployments") => Self::ListDeployments,
            ("GET", _) if path.starts_with("/config_instances/") && path.ends_with("/content") => {
                Self::GetConfigInstanceContent
            }
            ("GET", _) if path.starts_with("/deployments/") => Self::GetDeployment,
            ("PATCH", _) if path.starts_with("/deployments/") => Self::UpdateDeployment,
            ("GET", _) if path.starts_with("/releases/") => Self::GetRelease,
            ("GET", _) if path.starts_with("/git_commits/") => Self::GetGitCommit,
            ("GET", _) if path.starts_with("/file_rules/") => Self::GetFileRule,
            ("POST", _) if path.starts_with("/uploads/") && path.ends_with("/credentials") => {
                Self::VendUploadCredentials
            }
            ("POST", _) if path.starts_with("/uploads/") && path.ends_with("/confirm") => {
                Self::ConfirmUpload
            }
            ("POST", "/uploads") => Self::CreateUpload,
            ("POST", "/calibrations") => Self::CreateCalibration,
            ("POST", "/calibrations/invalidate") => Self::InvalidateCalibration,
            ("GET", "/calibrations/latest") => Self::ListLatestCalibrations,
            ("GET", _) if path.starts_with("/calibrations/") && path.ends_with("/content") => {
                Self::GetCalibrationContent
            }
            _ => panic!("MockClient: unhandled route: {method} {path}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CapturedRequest {
    pub call: Call,
    pub method: reqwest::Method,
    pub path: String,
    pub url: String,
    pub query: Vec<(String, String)>,
    pub body: Option<String>,
    pub token: Option<String>,
}
