// internal crates
use super::*;

#[test]
fn converts_staged_deployment() {
    let now = fixed_time();
    let dpl = Deployment {
        id: "dpl-1".into(),
        description: "staging deploy".into(),
        activity_status: DplActivity::Staged,
        error_status: DplErrStatus::None,
        target_status: DplTarget::Staged,
        device_id: "dev-1".into(),
        release_id: "rls-1".into(),
        created_at: now,
        updated_at: now,
        ..Default::default()
    };

    let expected = openapi::Deployment {
        object: openapi::deployment::Object::Deployment,
        id: "dpl-1".into(),
        description: "staging deploy".into(),
        status: openapi::DeploymentStatus::DEPLOYMENT_STATUS_STAGED,
        activity_status: openapi::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_STAGED,
        error_status: openapi::DeploymentErrorStatus::DEPLOYMENT_ERROR_STATUS_NONE,
        target_status: openapi::DeploymentTargetStatus::DEPLOYMENT_TARGET_STATUS_STAGED,
        device_id: "dev-1".into(),
        release_id: "rls-1".into(),
        created_at: now.to_rfc3339(),
    };

    let sdk: openapi::Deployment = (&dpl).into();
    assert_eq!(sdk, expected);
}

#[test]
fn converts_deployed_deployment() {
    let now = fixed_time();
    let dpl = Deployment {
        id: "dpl-2".into(),
        description: "production deploy".into(),
        activity_status: DplActivity::Deployed,
        error_status: DplErrStatus::None,
        target_status: DplTarget::Deployed,
        device_id: "dev-1".into(),
        release_id: "rls-1".into(),
        created_at: now,
        updated_at: now,
        ..Default::default()
    };

    let expected = openapi::Deployment {
        object: openapi::deployment::Object::Deployment,
        id: "dpl-2".into(),
        description: "production deploy".into(),
        status: openapi::DeploymentStatus::DEPLOYMENT_STATUS_DEPLOYED,
        activity_status: openapi::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_DEPLOYED,
        error_status: openapi::DeploymentErrorStatus::DEPLOYMENT_ERROR_STATUS_NONE,
        target_status: openapi::DeploymentTargetStatus::DEPLOYMENT_TARGET_STATUS_DEPLOYED,
        device_id: "dev-1".into(),
        release_id: "rls-1".into(),
        created_at: now.to_rfc3339(),
    };

    let sdk: openapi::Deployment = (&dpl).into();
    assert_eq!(sdk, expected);
}

#[test]
fn converts_failed_deployment() {
    let now = fixed_time();
    let dpl = Deployment {
        id: "dpl-3".into(),
        description: "broken deploy".into(),
        activity_status: DplActivity::Queued,
        error_status: DplErrStatus::Failed,
        target_status: DplTarget::Deployed,
        device_id: "dev-1".into(),
        release_id: "rls-1".into(),
        created_at: now,
        updated_at: now,
        ..Default::default()
    };

    let expected = openapi::Deployment {
        object: openapi::deployment::Object::Deployment,
        id: "dpl-3".into(),
        description: "broken deploy".into(),
        status: openapi::DeploymentStatus::DEPLOYMENT_STATUS_FAILED,
        activity_status: openapi::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_QUEUED,
        error_status: openapi::DeploymentErrorStatus::DEPLOYMENT_ERROR_STATUS_FAILED,
        target_status: openapi::DeploymentTargetStatus::DEPLOYMENT_TARGET_STATUS_DEPLOYED,
        device_id: "dev-1".into(),
        release_id: "rls-1".into(),
        created_at: now.to_rfc3339(),
    };

    let sdk: openapi::Deployment = (&dpl).into();
    assert_eq!(sdk, expected);
}

#[test]
fn converts_retrying_deployment() {
    let now = fixed_time();
    let dpl = Deployment {
        id: "dpl-4".into(),
        description: "retrying deploy".into(),
        activity_status: DplActivity::Queued,
        error_status: DplErrStatus::Retrying,
        target_status: DplTarget::Deployed,
        device_id: "dev-1".into(),
        release_id: "rls-1".into(),
        created_at: now,
        updated_at: now,
        ..Default::default()
    };

    let expected = openapi::Deployment {
        object: openapi::deployment::Object::Deployment,
        id: "dpl-4".into(),
        description: "retrying deploy".into(),
        status: openapi::DeploymentStatus::DEPLOYMENT_STATUS_RETRYING,
        activity_status: openapi::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_QUEUED,
        error_status: openapi::DeploymentErrorStatus::DEPLOYMENT_ERROR_STATUS_RETRYING,
        target_status: openapi::DeploymentTargetStatus::DEPLOYMENT_TARGET_STATUS_DEPLOYED,
        device_id: "dev-1".into(),
        release_id: "rls-1".into(),
        created_at: now.to_rfc3339(),
    };

    let sdk: openapi::Deployment = (&dpl).into();
    assert_eq!(sdk, expected);
}
