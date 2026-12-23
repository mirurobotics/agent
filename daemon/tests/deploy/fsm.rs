// internal crates
use miru_daemon::deploy::fsm::{next_action, NextAction};
use miru_daemon::models::{Deployment, DplActivity, DplErrStatus, DplTarget};

// external crates
use chrono::TimeDelta;

fn with_error_status(error_status: DplErrStatus) -> Vec<Deployment> {
    let mut deployments = Vec::new();
    for activity in DplActivity::variants() {
        for target in DplTarget::variants() {
            deployments.push(Deployment {
                activity_status: activity,
                target_status: target,
                error_status,
                ..Default::default()
            });
        }
    }
    deployments
}

fn assert_success_cooldown(actual: &Deployment, deployment: &Deployment, recovered: bool) {
    if recovered {
        assert!(
            !actual.is_in_cooldown(),
            "cooldown should be cleared on recovery"
        );
    } else {
        assert_eq!(
            actual.cooldown_ends_at, deployment.cooldown_ends_at,
            "cooldown should be unchanged when not recovering"
        );
    }
}

fn with_cooldown(deployments: Vec<Deployment>, cooldown: TimeDelta) -> Vec<Deployment> {
    deployments
        .into_iter()
        .map(|mut deployment| {
            deployment.set_cooldown(cooldown);
            deployment
        })
        .collect()
}

fn with_attempts(deployments: Vec<Deployment>, attempts: u32) -> Vec<Deployment> {
    deployments
        .into_iter()
        .map(|mut deployment| {
            deployment.attempts = attempts;
            deployment
        })
        .collect()
}

mod next_action_fn {
    use super::*;

    const ACTIONABLE_ERROR_STATUSES: [DplErrStatus; 2] =
        [DplErrStatus::None, DplErrStatus::Retrying];

    struct Expected {
        staged: NextAction,
        deployed: NextAction,
        archived: NextAction,
    }

    // From the FSM table:
    //
    //  target\activity | Drifted | Staged | Queued  | Deployed | Removing | Archived
    //  ----------------+---------+--------+---------+----------+----------+---------
    //  Staged          | None    | None   | Archive | Remove   | Remove | None
    //  Deployed        | None    | None   | Deploy  | None     | Deploy | Deploy
    //  Archived        | Archive | Archive| Archive | Remove   | Remove | None
    #[test]
    fn drifted_activity() {
        validate_for_activity(
            DplActivity::Drifted,
            Expected {
                staged: NextAction::None,
                deployed: NextAction::None,
                archived: NextAction::Archive,
            },
        );
    }

    #[test]
    fn staged_activity() {
        validate_for_activity(
            DplActivity::Staged,
            Expected {
                staged: NextAction::None,
                deployed: NextAction::None,
                archived: NextAction::Archive,
            },
        );
    }

    #[test]
    fn queued_activity() {
        validate_for_activity(
            DplActivity::Queued,
            Expected {
                staged: NextAction::Archive,
                deployed: NextAction::Deploy,
                archived: NextAction::Archive,
            },
        );
    }

    #[test]
    fn deployed_activity() {
        validate_for_activity(
            DplActivity::Deployed,
            Expected {
                staged: NextAction::Remove,
                deployed: NextAction::None,
                archived: NextAction::Remove,
            },
        );
    }

    #[test]
    fn removing_activity() {
        validate_for_activity(
            DplActivity::Removing,
            Expected {
                staged: NextAction::Remove,
                deployed: NextAction::Deploy,
                archived: NextAction::Remove,
            },
        );
    }

    #[test]
    fn archived_activity() {
        validate_for_activity(
            DplActivity::Archived,
            Expected {
                staged: NextAction::None,
                deployed: NextAction::Deploy,
                archived: NextAction::None,
            },
        );
    }

    fn validate_for_activity(activity: DplActivity, actionable: Expected) {
        let mut deployment = Deployment {
            activity_status: activity,
            ..Default::default()
        };

        for error_status in ACTIONABLE_ERROR_STATUSES {
            deployment.error_status = error_status;
            validate_next_actions(deployment.clone(), &actionable);
        }

        let cooldown = TimeDelta::minutes(60);
        let wait_all = Expected {
            staged: NextAction::Wait(cooldown),
            deployed: NextAction::Wait(cooldown),
            archived: NextAction::Wait(cooldown),
        };
        for error_status in ACTIONABLE_ERROR_STATUSES {
            deployment.error_status = error_status;
            deployment.set_cooldown(cooldown);
            validate_next_actions(deployment.clone(), &wait_all);
        }

        let none_all = Expected {
            staged: NextAction::None,
            deployed: NextAction::None,
            archived: NextAction::None,
        };
        deployment.error_status = DplErrStatus::Failed;
        validate_next_actions(deployment.clone(), &none_all);
    }

    fn validate_next_actions(mut deployment: Deployment, expected: &Expected) {
        deployment.target_status = DplTarget::Staged;
        validate_next_action(expected.staged, next_action(&deployment));
        deployment.target_status = DplTarget::Deployed;
        validate_next_action(expected.deployed, next_action(&deployment));
        deployment.target_status = DplTarget::Archived;
        validate_next_action(expected.archived, next_action(&deployment));
    }

    fn validate_next_action(expected: NextAction, actual: NextAction) {
        let expected_wait_time = match expected {
            NextAction::Wait(expected_wait_time) => expected_wait_time,
            _ => {
                assert_eq!(expected, actual);
                return;
            }
        };

        let actual_wait_time = match actual {
            NextAction::Wait(actual_wait_time) => actual_wait_time,
            _ => {
                assert_eq!(expected, actual);
                return;
            }
        };

        validate_eq_wait_time(
            expected_wait_time,
            actual_wait_time,
            TimeDelta::milliseconds(250),
        );
    }

    fn validate_eq_wait_time(expected: TimeDelta, actual: TimeDelta, tol: TimeDelta) {
        assert!(
            expected - actual > -tol,
            "expected wait time {expected} is not equal to actual wait time {actual}",
        );
        assert!(
            expected - actual < tol,
            "expected wait time {expected} is not equal to actual wait time {actual}",
        );
    }
}

#[path = "fsm_error.rs"]
mod error;

#[path = "fsm_removal.rs"]
mod removal;

#[path = "fsm_deploy.rs"]
mod deploy;
