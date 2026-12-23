// internal crates
use crate::models::status::impl_status_enum;
use backend_api::models as backend_client;

// external crates
use serde::Serialize;
use tracing::warn;

// =========================== DEPLOYMENT TARGET STATUS ============================== //
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum DplTarget {
    #[default]
    Staged,
    Deployed,
    Archived,
}

impl_status_enum!(
    enum DplTarget,
    default: Staged,
    label: "deployment target status",
    log: warn,
    backend_type: backend_client::DeploymentTargetStatus,
    unknown_backend: backend_client::DeploymentTargetStatus::DeploymentTargetStatusUnknown,
    mappings: [
        Staged => "staged" =>
            backend_client::DeploymentTargetStatus::DEPLOYMENT_TARGET_STATUS_STAGED,
        Deployed => "deployed" =>
            backend_client::DeploymentTargetStatus::DEPLOYMENT_TARGET_STATUS_DEPLOYED,
        Archived => "archived" =>
            backend_client::DeploymentTargetStatus::DEPLOYMENT_TARGET_STATUS_ARCHIVED,
    ]
);

// ========================= DEPLOYMENT ACTIVITY STATUS ============================= //
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum DplActivity {
    #[default]
    Drifted,
    Staged,
    Queued,
    Deployed,
    Removing,
    Archived,
}

impl_status_enum!(
    enum DplActivity,
    default: Drifted,
    label: "deployment activity status",
    log: warn,
    backend_type: backend_client::DeploymentActivityStatus,
    unknown_backend: backend_client::DeploymentActivityStatus::DeploymentActivityStatusUnknown,
    mappings: [
        Drifted => "drifted" =>
            backend_client::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_DRIFTED,
        Staged => "staged" =>
            backend_client::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_STAGED,
        Queued => "queued" =>
            backend_client::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_QUEUED,
        Deployed => "deployed" =>
            backend_client::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_DEPLOYED,
        Removing => "removing" =>
            backend_client::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_REMOVING,
        Archived => "archived" =>
            backend_client::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_ARCHIVED,
    ]
);

// =========================== DEPLOYMENT ERROR STATUS =============================== //
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum DplErrStatus {
    #[default]
    None,
    Failed,
    Retrying,
}

impl_status_enum!(
    enum DplErrStatus,
    default: None,
    label: "deployment error status",
    log: warn,
    backend_type: backend_client::DeploymentErrorStatus,
    unknown_backend: backend_client::DeploymentErrorStatus::DeploymentErrorStatusUnknown,
    mappings: [
        None => "none" =>
            backend_client::DeploymentErrorStatus::DEPLOYMENT_ERROR_STATUS_NONE,
        Failed => "failed" =>
            backend_client::DeploymentErrorStatus::DEPLOYMENT_ERROR_STATUS_FAILED,
        Retrying => "retrying" =>
            backend_client::DeploymentErrorStatus::DEPLOYMENT_ERROR_STATUS_RETRYING,
    ]
);

// =============================== DEPLOYMENT STATUS ================================ //
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum DplStatus {
    #[default]
    Drifted,
    Staged,
    Queued,
    Deployed,
    Removing,
    Archived,
    Failed,
    Retrying,
}

impl DplStatus {
    pub fn from_activity_and_error(
        activity_status: &DplActivity,
        error_status: &DplErrStatus,
    ) -> DplStatus {
        match error_status {
            DplErrStatus::None => match activity_status {
                DplActivity::Drifted => DplStatus::Drifted,
                DplActivity::Staged => DplStatus::Staged,
                DplActivity::Queued => DplStatus::Queued,
                DplActivity::Deployed => DplStatus::Deployed,
                DplActivity::Removing => DplStatus::Removing,
                DplActivity::Archived => DplStatus::Archived,
            },
            DplErrStatus::Retrying => DplStatus::Retrying,
            DplErrStatus::Failed => DplStatus::Failed,
        }
    }
}

impl_status_enum!(
    enum DplStatus,
    default: Drifted,
    label: "deployment status",
    log: warn,
    backend_type: backend_client::DeploymentStatus,
    unknown_backend: backend_client::DeploymentStatus::DeploymentStatusUnknown,
    mappings: [
        Drifted => "drifted" =>
            backend_client::DeploymentStatus::DEPLOYMENT_STATUS_DRIFTED,
        Staged => "staged" =>
            backend_client::DeploymentStatus::DEPLOYMENT_STATUS_STAGED,
        Queued => "queued" =>
            backend_client::DeploymentStatus::DEPLOYMENT_STATUS_QUEUED,
        Deployed => "deployed" =>
            backend_client::DeploymentStatus::DEPLOYMENT_STATUS_DEPLOYED,
        Removing => "removing" =>
            backend_client::DeploymentStatus::DEPLOYMENT_STATUS_REMOVING,
        Archived => "archived" =>
            backend_client::DeploymentStatus::DEPLOYMENT_STATUS_ARCHIVED,
        Failed => "failed" =>
            backend_client::DeploymentStatus::DEPLOYMENT_STATUS_FAILED,
        Retrying => "retrying" =>
            backend_client::DeploymentStatus::DEPLOYMENT_STATUS_RETRYING,
    ]
);
