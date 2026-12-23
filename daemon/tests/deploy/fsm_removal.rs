// internal crates
use super::*;
use miru_daemon::deploy::fsm::{archive, removing};

// external crates
use chrono::Utc;

#[test]
fn remove_error_status_none() {
    for deployment in with_error_status(DplErrStatus::None) {
        validate_remove_transition(deployment, DplErrStatus::None);
    }
}

#[test]
fn remove_error_status_retrying() {
    for deployment in with_error_status(DplErrStatus::Retrying) {
        match deployment.target_status {
            DplTarget::Staged | DplTarget::Archived => {
                validate_remove_transition(deployment, DplErrStatus::None)
            }
            DplTarget::Deployed => validate_remove_transition(deployment, DplErrStatus::Retrying),
        }
    }
}

#[test]
fn remove_error_status_failed() {
    for deployment in with_error_status(DplErrStatus::Failed) {
        validate_remove_transition(deployment, DplErrStatus::Failed);
    }
}

#[test]
fn remove_preserves_attempts_when_not_recovering() {
    for deployment in with_attempts(with_error_status(DplErrStatus::None), 5) {
        validate_remove_transition(deployment, DplErrStatus::None);
    }
    for deployment in with_attempts(with_error_status(DplErrStatus::Failed), 5) {
        validate_remove_transition(deployment, DplErrStatus::Failed);
    }
}

#[test]
fn remove_resets_attempts_on_recovery() {
    for deployment in with_attempts(with_error_status(DplErrStatus::Retrying), 5) {
        match deployment.target_status {
            DplTarget::Staged | DplTarget::Archived => {
                validate_remove_transition(deployment, DplErrStatus::None)
            }
            DplTarget::Deployed => validate_remove_transition(deployment, DplErrStatus::Retrying),
        }
    }
}

#[test]
fn remove_clears_cooldown_on_recovery() {
    let deployments = with_cooldown(
        with_attempts(with_error_status(DplErrStatus::Retrying), 3),
        TimeDelta::minutes(5),
    );
    for deployment in deployments {
        match deployment.target_status {
            DplTarget::Staged | DplTarget::Archived => {
                validate_remove_transition(deployment, DplErrStatus::None)
            }
            DplTarget::Deployed => validate_remove_transition(deployment, DplErrStatus::Retrying),
        }
    }
}

#[test]
fn remove_preserves_pre_existing_deployed_at() {
    let past = Utc::now() - TimeDelta::hours(1);
    for mut deployment in with_error_status(DplErrStatus::None) {
        deployment.deployed_at = Some(past);
        validate_remove_transition(deployment, DplErrStatus::None);
    }
}

fn validate_remove_transition(deployment: Deployment, expected_err_status: DplErrStatus) {
    let before = Utc::now();
    let actual = archive(deployment.clone());
    let after = Utc::now();

    let recovered = deployment.error_status == DplErrStatus::Retrying
        && expected_err_status == DplErrStatus::None;

    assert_success_cooldown(&actual, &deployment, recovered);

    let archived_at = actual.archived_at.expect("archived_at should be set");
    assert!(
        archived_at >= before && archived_at <= after,
        "archived_at should be approximately now",
    );
    assert_eq!(
        actual.deployed_at, deployment.deployed_at,
        "deployed_at should be preserved from input",
    );

    let expected = Deployment {
        activity_status: DplActivity::Archived,
        error_status: expected_err_status,
        attempts: if recovered { 0 } else { deployment.attempts },
        cooldown_ends_at: actual.cooldown_ends_at,
        archived_at: actual.archived_at,
        ..deployment.clone()
    };
    assert!(
        expected == actual,
        "expected:\n{expected:?}\n actual:\n{actual:?}\n",
    );
}

#[test]
fn removing_error_status_none() {
    for deployment in with_error_status(DplErrStatus::None) {
        validate_removing_transition(deployment);
    }
}

#[test]
fn removing_error_status_retrying() {
    for deployment in with_error_status(DplErrStatus::Retrying) {
        validate_removing_transition(deployment);
    }
}

#[test]
fn removing_error_status_failed() {
    for deployment in with_error_status(DplErrStatus::Failed) {
        validate_removing_transition(deployment);
    }
}

#[test]
fn removing_preserves_attempts() {
    for deployment in with_attempts(with_error_status(DplErrStatus::None), 5) {
        validate_removing_transition(deployment);
    }
    for deployment in with_attempts(with_error_status(DplErrStatus::Retrying), 5) {
        validate_removing_transition(deployment);
    }
}

#[test]
fn removing_preserves_cooldown() {
    let deployments = with_cooldown(
        with_attempts(with_error_status(DplErrStatus::Retrying), 3),
        TimeDelta::minutes(5),
    );
    for deployment in deployments {
        validate_removing_transition(deployment);
    }
}

#[test]
fn removing_preserves_pre_existing_timestamps() {
    let past = Utc::now() - TimeDelta::hours(1);
    for mut deployment in with_error_status(DplErrStatus::None) {
        deployment.deployed_at = Some(past);
        deployment.archived_at = Some(past);
        validate_removing_transition(deployment);
    }
}

fn validate_removing_transition(deployment: Deployment) {
    let actual = removing(deployment.clone());

    assert_eq!(
        actual.deployed_at, deployment.deployed_at,
        "deployed_at should be preserved",
    );
    assert_eq!(
        actual.archived_at, deployment.archived_at,
        "archived_at should be preserved",
    );

    assert_eq!(
        actual.cooldown_ends_at, deployment.cooldown_ends_at,
        "cooldown should be unchanged",
    );

    let expected = Deployment {
        activity_status: DplActivity::Removing,
        ..deployment.clone()
    };
    assert!(
        expected == actual,
        "expected:\n{expected:?}\n actual:\n{actual:?}\n",
    );
}
