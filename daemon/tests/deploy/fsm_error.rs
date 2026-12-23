// internal crates
use super::*;
use miru_daemon::cooldown;
use miru_daemon::deploy::fsm::{error, RetryPolicy};
use miru_daemon::errors::Error;

// external crates
use chrono::Utc;

#[derive(Debug, thiserror::Error)]
#[error("MockError")]
struct MockError {
    network_err: bool,
}

impl MockError {
    fn new(network_err: bool) -> Self {
        Self { network_err }
    }
}

impl Error for MockError {
    fn is_network_conn_err(&self) -> bool {
        self.network_err
    }
}

#[test]
fn error_transition() {
    let retry_policy = RetryPolicy {
        max_attempts: 5,
        backoff: cooldown::Backoff {
            base_secs: 1,
            growth_factor: 2,
            max_secs: 60,
        },
    };

    let attempt_counts = [
        0,
        retry_policy.max_attempts - 2,
        retry_policy.max_attempts - 1,
        retry_policy.max_attempts + 1,
    ];
    let mut deployments = Vec::new();
    for attempts in attempt_counts {
        for mut deployment in all_status_combos() {
            deployment.attempts = attempts;
            deployments.push(deployment);
        }
    }

    let flags = [(false, false), (false, true), (true, false), (true, true)];
    for (network_err, bump_attempts) in flags {
        for deployment in deployments.clone() {
            validate_error_transition(
                deployment,
                &retry_policy,
                &MockError::new(network_err),
                bump_attempts,
            );
        }
    }
}

fn validate_error_transition(
    deployment: Deployment,
    retry_policy: &RetryPolicy,
    err: &impl Error,
    bump_attempts: bool,
) {
    let attempts = if bump_attempts && !err.is_network_conn_err() {
        deployment.attempts + 1
    } else {
        deployment.attempts
    };
    let expected_err_status = if attempts >= retry_policy.max_attempts
        || deployment.error_status == DplErrStatus::Failed
    {
        DplErrStatus::Failed
    } else {
        DplErrStatus::Retrying
    };
    let actual = error(deployment.clone(), retry_policy, err, bump_attempts);

    let now = Utc::now();
    let cooldown = cooldown::calc(&retry_policy.backoff, attempts);
    let expected_ends_at = now + TimeDelta::seconds(cooldown);
    assert_cooldown_ends_near(actual.cooldown_ends_at, expected_ends_at);

    let expected = Deployment {
        error_status: expected_err_status,
        attempts,
        cooldown_ends_at: actual.cooldown_ends_at,
        ..deployment.clone()
    };
    assert!(
        expected == actual,
        "expected:\n{expected:?}\n actual:\n{actual:?}\n",
    );
}

fn assert_cooldown_ends_near(actual: chrono::DateTime<Utc>, expected: chrono::DateTime<Utc>) {
    assert!(
        actual <= expected,
        "actual:\n{actual:?}\n expected:\n{expected:?}\n",
    );
    assert!(
        actual >= expected - TimeDelta::seconds(1),
        "actual:\n{actual:?}\n expected:\n{expected:?}\n",
    );
}

fn all_status_combos() -> Vec<Deployment> {
    let mut deployments = Vec::new();
    for err in DplErrStatus::variants() {
        deployments.extend(with_error_status(err));
    }
    deployments
}
