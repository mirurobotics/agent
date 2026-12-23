// internal crates
use crate::deploy::fsm::*;
use crate::models::{Deployment, DplActivity, DplErrStatus, DplTarget};

mod has_recovered_fn {
    use super::*;

    // error_status != Retrying → always false (early return)
    #[test]
    fn non_retrying_always_false() {
        let mut deployments = Vec::new();
        for err in [DplErrStatus::None, DplErrStatus::Failed] {
            for target in DplTarget::variants() {
                deployments.push(Deployment {
                    error_status: err,
                    target_status: target,
                    ..Default::default()
                });
            }
        }
        for deployment in deployments {
            let err = deployment.error_status;
            let target = deployment.target_status;
            for activity in DplActivity::variants() {
                assert!(
                    !has_recovered(&deployment, activity),
                    "expected false for error={err:?}, target={target:?}, activity={activity:?}",
                );
            }
        }
    }

    //  When error=Retrying, recovery depends on (target, new_activity):
    //
    //  target \ activity | Drifted | Staged | Queued | Deployed | Removing | Archived
    //  ------------------+---------+--------+--------+----------+----------+---------
    //  Staged            |  true   |  true  |  true  |  false   |  false   |  true
    //  Deployed          |  false  |  false |  false |  true    |  false   |  false
    //  Archived          |  false  |  false |  false |  false   |  false   |  true
    struct Case {
        target: DplTarget,
        new_activity: DplActivity,
        recovered: bool,
    }

    #[test]
    fn retrying_recovery_table() {
        let table = vec![
            Case {
                target: DplTarget::Staged,
                new_activity: DplActivity::Drifted,
                recovered: true,
            },
            Case {
                target: DplTarget::Staged,
                new_activity: DplActivity::Staged,
                recovered: true,
            },
            Case {
                target: DplTarget::Staged,
                new_activity: DplActivity::Queued,
                recovered: true,
            },
            Case {
                target: DplTarget::Staged,
                new_activity: DplActivity::Deployed,
                recovered: false,
            },
            Case {
                target: DplTarget::Staged,
                new_activity: DplActivity::Removing,
                recovered: false,
            },
            Case {
                target: DplTarget::Staged,
                new_activity: DplActivity::Archived,
                recovered: true,
            },
            Case {
                target: DplTarget::Deployed,
                new_activity: DplActivity::Drifted,
                recovered: false,
            },
            Case {
                target: DplTarget::Deployed,
                new_activity: DplActivity::Staged,
                recovered: false,
            },
            Case {
                target: DplTarget::Deployed,
                new_activity: DplActivity::Queued,
                recovered: false,
            },
            Case {
                target: DplTarget::Deployed,
                new_activity: DplActivity::Deployed,
                recovered: true,
            },
            Case {
                target: DplTarget::Deployed,
                new_activity: DplActivity::Removing,
                recovered: false,
            },
            Case {
                target: DplTarget::Deployed,
                new_activity: DplActivity::Archived,
                recovered: false,
            },
            Case {
                target: DplTarget::Archived,
                new_activity: DplActivity::Drifted,
                recovered: false,
            },
            Case {
                target: DplTarget::Archived,
                new_activity: DplActivity::Staged,
                recovered: false,
            },
            Case {
                target: DplTarget::Archived,
                new_activity: DplActivity::Queued,
                recovered: false,
            },
            Case {
                target: DplTarget::Archived,
                new_activity: DplActivity::Deployed,
                recovered: false,
            },
            Case {
                target: DplTarget::Archived,
                new_activity: DplActivity::Removing,
                recovered: false,
            },
            Case {
                target: DplTarget::Archived,
                new_activity: DplActivity::Archived,
                recovered: true,
            },
        ];

        for case in table {
            let deployment = Deployment {
                error_status: DplErrStatus::Retrying,
                target_status: case.target,
                ..Default::default()
            };
            assert_eq!(
                has_recovered(&deployment, case.new_activity),
                case.recovered,
                "target={:?}, new_activity={:?}: expected {}",
                case.target,
                case.new_activity,
                case.recovered,
            );
        }
    }
}
