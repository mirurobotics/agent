// internal crates
use super::*;
use miru_daemon::deploy::fsm::deploy;

// external crates
use chrono::Utc;

#[test]
fn deploy_error_status_none() {
    for deployment in with_error_status(DplErrStatus::None) {
        validate_deploy_transition(deployment, DplErrStatus::None);
    }
}

#[test]
fn deploy_error_status_retrying() {
    for deployment in with_error_status(DplErrStatus::Retrying) {
        match deployment.target_status {
            DplTarget::Deployed => validate_deploy_transition(deployment, DplErrStatus::None),
            _ => validate_deploy_transition(deployment, DplErrStatus::Retrying),
        }
    }
}

#[test]
fn deploy_error_status_failed() {
    for deployment in with_error_status(DplErrStatus::Failed) {
        validate_deploy_transition(deployment, DplErrStatus::Failed);
    }
}

#[test]
fn deploy_preserves_attempts_when_not_recovering() {
    for deployment in with_attempts(with_error_status(DplErrStatus::None), 5) {
        validate_deploy_transition(deployment, DplErrStatus::None);
    }
    for deployment in with_attempts(with_error_status(DplErrStatus::Failed), 5) {
        validate_deploy_transition(deployment, DplErrStatus::Failed);
    }
}

#[test]
fn deploy_resets_attempts_on_recovery() {
    for deployment in with_attempts(with_error_status(DplErrStatus::Retrying), 5) {
        match deployment.target_status {
            DplTarget::Deployed => validate_deploy_transition(deployment, DplErrStatus::None),
            _ => validate_deploy_transition(deployment, DplErrStatus::Retrying),
        }
    }
}

#[test]
fn deploy_clears_cooldown_on_recovery() {
    let deployments = with_cooldown(
        with_attempts(with_error_status(DplErrStatus::Retrying), 3),
        TimeDelta::minutes(5),
    );
    for deployment in deployments {
        match deployment.target_status {
            DplTarget::Deployed => validate_deploy_transition(deployment, DplErrStatus::None),
            _ => validate_deploy_transition(deployment, DplErrStatus::Retrying),
        }
    }
}

#[test]
fn deploy_preserves_pre_existing_archived_at() {
    let past = Utc::now() - TimeDelta::hours(1);
    for mut deployment in with_error_status(DplErrStatus::None) {
        deployment.archived_at = Some(past);
        validate_deploy_transition(deployment, DplErrStatus::None);
    }
}

fn validate_deploy_transition(deployment: Deployment, expected_err_status: DplErrStatus) {
    let before = Utc::now();
    let actual = deploy(deployment.clone());
    let after = Utc::now();

    let recovered = deployment.error_status == DplErrStatus::Retrying
        && expected_err_status == DplErrStatus::None;

    assert_success_cooldown(&actual, &deployment, recovered);

    let deployed_at = actual.deployed_at.expect("deployed_at should be set");
    assert!(
        deployed_at >= before && deployed_at <= after,
        "deployed_at should be approximately now",
    );
    assert_eq!(
        actual.archived_at, deployment.archived_at,
        "archived_at should be preserved from input",
    );

    let expected = Deployment {
        activity_status: DplActivity::Deployed,
        error_status: expected_err_status,
        attempts: if recovered { 0 } else { deployment.attempts },
        cooldown_ends_at: actual.cooldown_ends_at,
        deployed_at: actual.deployed_at,
        ..deployment.clone()
    };
    assert!(
        expected == actual,
        "expected:\n{expected:?}\n actual:\n{actual:?}\n",
    );
}
