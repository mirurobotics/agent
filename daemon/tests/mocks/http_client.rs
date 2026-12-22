// standard crates
use std::sync::{Arc, Mutex};

// internal crates
use backend_api::models::{
    BaseFileRule as BackendFileRule, Calibration, CalibrationList, Deployment as BackendDeployment,
    DeploymentList, Device, Error as ApiError, ErrorResponse, GitCommit as BackendGitCommit,
    Release as BackendRelease, TokenResponse, Upload, UploadCredentials, UploadWithCredentials,
};
use miru_daemon::http::{self, errors::MockErr, request::Params, HTTPErr};

// external crates
use axum::http::StatusCode;
use axum::Json;
use axum::Router;
use reqwest::Method;
use serde::Serialize;
use tokio::net::TcpListener;
use tokio::time::Duration;

// ================================ MOCK CALL ======================================= //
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

// ================================ CAPTURED REQUEST ================================ //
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

// ================================ MOCK ERRORS ==================================== //
pub fn network_err() -> HTTPErr {
    HTTPErr::MockErr(MockErr {
        is_network_conn_err: true,
    })
}

pub fn app_err() -> HTTPErr {
    HTTPErr::MockErr(MockErr {
        is_network_conn_err: false,
    })
}

// ================================ MOCK CLIENT ==================================== //
type ListDeploymentsFn = Mutex<Box<dyn Fn() -> Result<DeploymentList, HTTPErr> + Send + Sync>>;
type SingleDeploymentFn = Mutex<Box<dyn Fn() -> Result<BackendDeployment, HTTPErr> + Send + Sync>>;
type SingleReleaseFn = Mutex<Box<dyn Fn() -> Result<BackendRelease, HTTPErr> + Send + Sync>>;
type SingleGitCommitFn = Mutex<Box<dyn Fn() -> Result<BackendGitCommit, HTTPErr> + Send + Sync>>;
type SingleFileRuleFn = Mutex<Box<dyn Fn() -> Result<BackendFileRule, HTTPErr> + Send + Sync>>;
type GetCfgInstContentFn = Mutex<Box<dyn Fn(&str) -> Result<String, HTTPErr> + Send + Sync>>;
type UpdateDeviceFn = Mutex<Box<dyn Fn() -> Result<Device, HTTPErr> + Send + Sync>>;
type GetDeviceFn = Mutex<Box<dyn Fn() -> Result<Device, HTTPErr> + Send + Sync>>;
type CreateUploadFn = Mutex<Box<dyn Fn() -> Result<UploadWithCredentials, HTTPErr> + Send + Sync>>;
type VendUploadCredentialsFn =
    Mutex<Box<dyn Fn() -> Result<UploadCredentials, HTTPErr> + Send + Sync>>;
type ConfirmUploadFn = Mutex<Box<dyn Fn() -> Result<Upload, HTTPErr> + Send + Sync>>;
type CreateCalibrationFn = Mutex<Box<dyn Fn() -> Result<Calibration, HTTPErr> + Send + Sync>>;
type ListLatestCalibrationsFn =
    Mutex<Box<dyn Fn() -> Result<CalibrationList, HTTPErr> + Send + Sync>>;
type GetCalibrationContentFn = Mutex<Box<dyn Fn(&str) -> Result<String, HTTPErr> + Send + Sync>>;
type InvalidateCalibrationFn = Mutex<Box<dyn Fn() -> Result<Calibration, HTTPErr> + Send + Sync>>;

pub struct MockClient {
    pub provision_device_fn: Box<dyn Fn() -> Result<Device, HTTPErr> + Send + Sync>,
    pub reprovision_device_fn: Box<dyn Fn() -> Result<Device, HTTPErr> + Send + Sync>,
    pub issue_device_token_fn: Box<dyn Fn() -> Result<TokenResponse, HTTPErr> + Send + Sync>,
    pub update_device_fn: UpdateDeviceFn,
    pub get_device_fn: GetDeviceFn,
    pub list_deployments_fn: ListDeploymentsFn,
    pub get_deployment_fn: SingleDeploymentFn,
    pub update_deployment_fn: SingleDeploymentFn,
    pub get_release_fn: SingleReleaseFn,
    pub get_git_commit_fn: SingleGitCommitFn,
    pub get_file_rule_fn: SingleFileRuleFn,
    pub get_cfg_inst_content_fn: GetCfgInstContentFn,
    pub create_upload_fn: CreateUploadFn,
    pub vend_upload_credentials_fn: VendUploadCredentialsFn,
    pub confirm_upload_fn: ConfirmUploadFn,
    pub create_calibration_fn: CreateCalibrationFn,
    pub list_latest_calibrations_fn: ListLatestCalibrationsFn,
    pub get_calibration_content_fn: GetCalibrationContentFn,
    pub invalidate_calibration_fn: InvalidateCalibrationFn,
    pub requests: Arc<Mutex<Vec<CapturedRequest>>>,
}

impl Default for MockClient {
    fn default() -> Self {
        Self {
            provision_device_fn: Box::new(|| Ok(Device::default())),
            reprovision_device_fn: Box::new(|| Ok(Device::default())),
            issue_device_token_fn: Box::new(|| Ok(TokenResponse::default())),
            update_device_fn: Mutex::new(Box::new(|| Ok(Device::default()))),
            get_device_fn: Mutex::new(Box::new(|| Ok(Device::default()))),
            list_deployments_fn: Mutex::new(Box::new(|| Ok(DeploymentList::default()))),
            get_deployment_fn: Mutex::new(Box::new(|| Ok(BackendDeployment::default()))),
            update_deployment_fn: Mutex::new(Box::new(|| Ok(BackendDeployment::default()))),
            get_release_fn: Mutex::new(Box::new(|| Ok(BackendRelease::default()))),
            get_git_commit_fn: Mutex::new(Box::new(|| Ok(BackendGitCommit::default()))),
            get_file_rule_fn: Mutex::new(Box::new(|| Ok(BackendFileRule::default()))),
            get_cfg_inst_content_fn: Mutex::new(Box::new(|_id| Ok("{}".to_string()))),
            create_upload_fn: Mutex::new(Box::new(|| Ok(UploadWithCredentials::default()))),
            vend_upload_credentials_fn: Mutex::new(Box::new(|| Ok(UploadCredentials::default()))),
            confirm_upload_fn: Mutex::new(Box::new(|| Ok(Upload::default()))),
            create_calibration_fn: Mutex::new(Box::new(|| Ok(Calibration::default()))),
            list_latest_calibrations_fn: Mutex::new(Box::new(|| Ok(CalibrationList::default()))),
            get_calibration_content_fn: Mutex::new(Box::new(|_id| Ok("{}".to_string()))),
            invalidate_calibration_fn: Mutex::new(Box::new(|| Ok(Calibration::default()))),
            requests: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl http::ClientI for MockClient {
    fn base_url(&self) -> &str {
        "http://mock"
    }

    async fn execute(
        &self,
        params: Params<'_>,
    ) -> Result<(String, miru_daemon::http::request::Meta), HTTPErr> {
        let meta = params.meta()?;
        let url_str = params.url;
        let path = url_str
            .strip_prefix(http::ClientI::base_url(self))
            .unwrap_or(url_str);
        let path = path.split('?').next().unwrap_or(path);
        let call = Self::match_route(&params.method, path);
        self.requests.lock().unwrap().push(CapturedRequest {
            call: call.clone(),
            method: params.method.clone(),
            path: path.to_string(),
            url: url_str.to_string(),
            query: params.query.clone(),
            body: params.body.clone(),
            token: params.token.map(|token| token.to_string()),
        });
        let text = self.handle_route(&call, path)?;
        Ok((text, meta))
    }
}

impl MockClient {
    pub fn set_update_device<F>(&self, handler: F)
    where
        F: Fn() -> Result<Device, HTTPErr> + Send + Sync + 'static,
    {
        *self.update_device_fn.lock().unwrap() = Box::new(handler);
    }

    pub fn set_get_device<F>(&self, handler: F)
    where
        F: Fn() -> Result<Device, HTTPErr> + Send + Sync + 'static,
    {
        *self.get_device_fn.lock().unwrap() = Box::new(handler);
    }

    pub fn set_list_all_deployments<F>(&self, handler: F)
    where
        F: Fn() -> Result<Vec<BackendDeployment>, HTTPErr> + Send + Sync + 'static,
    {
        *self.list_deployments_fn.lock().unwrap() = Box::new(move || {
            let data = handler()?;
            Ok(DeploymentList {
                total_count: Some(data.len() as i64),
                data,
                ..DeploymentList::default()
            })
        });
    }

    pub fn set_list_deployments_page<F>(&self, handler: F)
    where
        F: Fn() -> Result<DeploymentList, HTTPErr> + Send + Sync + 'static,
    {
        *self.list_deployments_fn.lock().unwrap() = Box::new(handler);
    }

    pub fn set_get_deployment<F>(&self, handler: F)
    where
        F: Fn() -> Result<BackendDeployment, HTTPErr> + Send + Sync + 'static,
    {
        *self.get_deployment_fn.lock().unwrap() = Box::new(handler);
    }

    pub fn set_update_deployment<F>(&self, handler: F)
    where
        F: Fn() -> Result<BackendDeployment, HTTPErr> + Send + Sync + 'static,
    {
        *self.update_deployment_fn.lock().unwrap() = Box::new(handler);
    }

    pub fn set_get_release<F>(&self, handler: F)
    where
        F: Fn() -> Result<BackendRelease, HTTPErr> + Send + Sync + 'static,
    {
        *self.get_release_fn.lock().unwrap() = Box::new(handler);
    }

    pub fn set_get_git_commit<F>(&self, handler: F)
    where
        F: Fn() -> Result<BackendGitCommit, HTTPErr> + Send + Sync + 'static,
    {
        *self.get_git_commit_fn.lock().unwrap() = Box::new(handler);
    }

    pub fn set_get_file_rule<F>(&self, handler: F)
    where
        F: Fn() -> Result<BackendFileRule, HTTPErr> + Send + Sync + 'static,
    {
        *self.get_file_rule_fn.lock().unwrap() = Box::new(handler);
    }

    pub fn set_get_cfg_inst_content<F>(&self, handler: F)
    where
        F: Fn(&str) -> Result<String, HTTPErr> + Send + Sync + 'static,
    {
        *self.get_cfg_inst_content_fn.lock().unwrap() = Box::new(handler);
    }

    pub fn set_create_upload<F>(&self, handler: F)
    where
        F: Fn() -> Result<UploadWithCredentials, HTTPErr> + Send + Sync + 'static,
    {
        *self.create_upload_fn.lock().unwrap() = Box::new(handler);
    }

    pub fn set_vend_upload_credentials<F>(&self, handler: F)
    where
        F: Fn() -> Result<UploadCredentials, HTTPErr> + Send + Sync + 'static,
    {
        *self.vend_upload_credentials_fn.lock().unwrap() = Box::new(handler);
    }

    pub fn set_confirm_upload<F>(&self, handler: F)
    where
        F: Fn() -> Result<Upload, HTTPErr> + Send + Sync + 'static,
    {
        *self.confirm_upload_fn.lock().unwrap() = Box::new(handler);
    }

    pub fn set_create_calibration<F>(&self, handler: F)
    where
        F: Fn() -> Result<Calibration, HTTPErr> + Send + Sync + 'static,
    {
        *self.create_calibration_fn.lock().unwrap() = Box::new(handler);
    }

    pub fn set_invalidate_calibration<F>(&self, handler: F)
    where
        F: Fn() -> Result<Calibration, HTTPErr> + Send + Sync + 'static,
    {
        *self.invalidate_calibration_fn.lock().unwrap() = Box::new(handler);
    }

    pub fn set_list_latest_calibrations<F>(&self, handler: F)
    where
        F: Fn() -> Result<CalibrationList, HTTPErr> + Send + Sync + 'static,
    {
        *self.list_latest_calibrations_fn.lock().unwrap() = Box::new(handler);
    }

    pub fn set_get_calibration_content<F>(&self, handler: F)
    where
        F: Fn(&str) -> Result<String, HTTPErr> + Send + Sync + 'static,
    {
        *self.get_calibration_content_fn.lock().unwrap() = Box::new(handler);
    }

    pub fn num_update_device_calls(&self) -> usize {
        self.call_count(Call::UpdateDevice)
    }

    pub fn num_get_device_calls(&self) -> usize {
        self.call_count(Call::GetDevice)
    }

    pub fn call_count(&self, target: Call) -> usize {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|request| request.call == target)
            .count()
    }

    pub fn requests(&self) -> Vec<CapturedRequest> {
        self.requests.lock().unwrap().clone()
    }

    // lint:allow(funclen) — route table; one arm per endpoint
    fn match_route(method: &reqwest::Method, path: &str) -> Call {
        match (method, path) {
            (method, path) if *method == Method::POST && path == "/devices/provision" => Call::ProvisionDevice,
            (method, path) if *method == Method::POST && path == "/devices/reprovision" => Call::ReprovisionDevice,
            (method, path) if *method == Method::POST && path.ends_with("/devices/token") => Call::IssueDeviceToken,
            (method, path) if *method == Method::PATCH && path.starts_with("/devices/") => Call::UpdateDevice,
            (method, path) if *method == Method::GET && path == "/device" => Call::GetDevice,
            (method, path) if *method == Method::GET && path == "/deployments" => Call::ListDeployments,
            (method, path)
                if *method == Method::GET
                    && path.starts_with("/config_instances/")
                    && path.ends_with("/content") =>
            {
                Call::GetConfigInstanceContent
            }
            (method, path) if *method == Method::GET && path.starts_with("/deployments/") => Call::GetDeployment,
            (method, path) if *method == Method::PATCH && path.starts_with("/deployments/") => {
                Call::UpdateDeployment
            }
            (method, path) if *method == Method::GET && path.starts_with("/releases/") => Call::GetRelease,
            (method, path) if *method == Method::GET && path.starts_with("/git_commits/") => Call::GetGitCommit,
            (method, path) if *method == Method::GET && path.starts_with("/file_rules/") => Call::GetFileRule,
            (method, path)
                if *method == Method::POST
                    && path.starts_with("/uploads/")
                    && path.ends_with("/credentials") =>
            {
                Call::VendUploadCredentials
            }
            (method, path)
                if *method == Method::POST && path.starts_with("/uploads/") && path.ends_with("/confirm") =>
            {
                Call::ConfirmUpload
            }
            (method, path) if *method == Method::POST && path == "/uploads" => Call::CreateUpload,
            (method, path) if *method == Method::POST && path == "/calibrations" => Call::CreateCalibration,
            (method, path) if *method == Method::POST && path == "/calibrations/invalidate" => {
                Call::InvalidateCalibration
            }
            (method, path) if *method == Method::GET && path == "/calibrations/latest" => {
                Call::ListLatestCalibrations
            }
            (method, path)
                if *method == Method::GET
                    && path.starts_with("/calibrations/")
                    && path.ends_with("/content") =>
            {
                Call::GetCalibrationContent
            }
            _ => panic!("MockClient: unhandled route: {method} {path}"),
        }
    }

    // lint:allow(funclen) — route dispatch table; one arm per Call variant
    fn handle_route(&self, call: &Call, path: &str) -> Result<String, HTTPErr> {
        match call {
            Call::ProvisionDevice => json(&(self.provision_device_fn)()?),
            Call::ReprovisionDevice => json(&(self.reprovision_device_fn)()?),
            Call::IssueDeviceToken => json(&(self.issue_device_token_fn)()?),
            Call::UpdateDevice => json(&(self.update_device_fn.lock().unwrap())()?),
            Call::GetDevice => json(&(self.get_device_fn.lock().unwrap())()?),
            Call::ListDeployments => {
                let list = (self.list_deployments_fn.lock().unwrap())()?;
                json(&list)
            }
            Call::GetDeployment => json(&(self.get_deployment_fn.lock().unwrap())()?),
            Call::UpdateDeployment => json(&(self.update_deployment_fn.lock().unwrap())()?),
            Call::GetRelease => json(&(self.get_release_fn.lock().unwrap())()?),
            Call::GetGitCommit => json(&(self.get_git_commit_fn.lock().unwrap())()?),
            Call::GetFileRule => json(&(self.get_file_rule_fn.lock().unwrap())()?),
            Call::CreateUpload => json(&(self.create_upload_fn.lock().unwrap())()?),
            Call::VendUploadCredentials => {
                json(&(self.vend_upload_credentials_fn.lock().unwrap())()?)
            }
            Call::ConfirmUpload => json(&(self.confirm_upload_fn.lock().unwrap())()?),
            Call::CreateCalibration => json(&(self.create_calibration_fn.lock().unwrap())()?),
            Call::GetConfigInstanceContent => {
                // Extract ID from /config_instances/{id}/content
                let id = path
                    .strip_prefix("/config_instances/")
                    .and_then(|rest| rest.strip_suffix("/content"))
                    .unwrap_or("");
                (self.get_cfg_inst_content_fn.lock().unwrap())(id)
            }
            Call::ListLatestCalibrations => {
                json(&(self.list_latest_calibrations_fn.lock().unwrap())()?)
            }
            Call::GetCalibrationContent => {
                let id = path
                    .strip_prefix("/calibrations/")
                    .and_then(|rest| rest.strip_suffix("/content"))
                    .unwrap_or("");
                (self.get_calibration_content_fn.lock().unwrap())(id)
            }
            Call::InvalidateCalibration => {
                json(&(self.invalidate_calibration_fn.lock().unwrap())()?)
            }
        }
    }
}

fn json<T: Serialize>(val: &T) -> Result<String, HTTPErr> {
    Ok(serde_json::to_string(val).unwrap())
}

// ================================ MOCK SERVER ==================================== //
pub struct Server {
    pub base_url: String,
    _handle: tokio::task::JoinHandle<()>,
}

pub async fn run_server(router: Router) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let handle = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    Server {
        base_url,
        _handle: handle,
    }
}

pub async fn ok() -> &'static str {
    "ok"
}

pub async fn hello() -> &'static str {
    "hello"
}

pub async fn empty() -> &'static str {
    ""
}

pub async fn echo(body: String) -> String {
    body
}

pub async fn json_response() -> Json<serde_json::Value> {
    Json(serde_json::json!({"name": "alice", "age": 30}))
}

pub async fn not_found() -> StatusCode {
    StatusCode::NOT_FOUND
}

pub async fn unauthorized() -> (StatusCode, Json<ErrorResponse>) {
    let body = ErrorResponse::new(ApiError::new(
        "invalid_jwt_auth".to_string(),
        std::collections::HashMap::new(),
        "invalid token".to_string(),
    ));
    (StatusCode::UNAUTHORIZED, Json(body))
}

pub async fn internal_server_error() -> StatusCode {
    StatusCode::INTERNAL_SERVER_ERROR
}

pub async fn bad_json() -> &'static str {
    "not valid json{"
}

pub async fn slow() -> &'static str {
    tokio::time::sleep(Duration::from_secs(5)).await;
    "done"
}
