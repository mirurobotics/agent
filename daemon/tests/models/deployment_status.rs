// internal crates
use backend_api::models as backend_client;
use miru_daemon::models::{DplActivity, DplErrStatus, DplStatus, DplTarget};

// harness
use crate::models::harnesses::{status_enum_tests, StatusCase, StatusEnumFixture};

// ─── target status enum tests ─────────────────────────────────────────────
impl StatusEnumFixture for DplTarget {
    type Backend = backend_client::DeploymentTargetStatus;

    fn cases() -> Vec<StatusCase<Self>> {
        vec![
            StatusCase {
                variant: DplTarget::Staged,
                wire: "staged",
                backend: backend_client::DeploymentTargetStatus::DEPLOYMENT_TARGET_STATUS_STAGED,
            },
            StatusCase {
                variant: DplTarget::Deployed,
                wire: "deployed",
                backend: backend_client::DeploymentTargetStatus::DEPLOYMENT_TARGET_STATUS_DEPLOYED,
            },
            StatusCase {
                variant: DplTarget::Archived,
                wire: "archived",
                backend: backend_client::DeploymentTargetStatus::DEPLOYMENT_TARGET_STATUS_ARCHIVED,
            },
        ]
    }
}

status_enum_tests!(DplTarget, backend);

// ─── activity status enum tests ──────────────────────────────────────────────
impl StatusEnumFixture for DplActivity {
    type Backend = backend_client::DeploymentActivityStatus;

    fn cases() -> Vec<StatusCase<Self>> {
        vec![
            StatusCase {
                variant: DplActivity::Drifted,
                wire: "drifted",
                backend:
                    backend_client::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_DRIFTED,
            },
            StatusCase {
                variant: DplActivity::Staged,
                wire: "staged",
                backend:
                    backend_client::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_STAGED,
            },
            StatusCase {
                variant: DplActivity::Queued,
                wire: "queued",
                backend:
                    backend_client::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_QUEUED,
            },
            StatusCase {
                variant: DplActivity::Deployed,
                wire: "deployed",
                backend:
                    backend_client::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_DEPLOYED,
            },
            StatusCase {
                variant: DplActivity::Removing,
                wire: "removing",
                backend:
                    backend_client::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_REMOVING,
            },
            StatusCase {
                variant: DplActivity::Archived,
                wire: "archived",
                backend:
                    backend_client::DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_ARCHIVED,
            },
        ]
    }
}

status_enum_tests!(DplActivity, backend);

// ─── error status enum tests ──────────────────────────────────────────────
impl StatusEnumFixture for DplErrStatus {
    type Backend = backend_client::DeploymentErrorStatus;

    fn cases() -> Vec<StatusCase<Self>> {
        vec![
            StatusCase {
                variant: DplErrStatus::None,
                wire: "none",
                backend: backend_client::DeploymentErrorStatus::DEPLOYMENT_ERROR_STATUS_NONE,
            },
            StatusCase {
                variant: DplErrStatus::Failed,
                wire: "failed",
                backend: backend_client::DeploymentErrorStatus::DEPLOYMENT_ERROR_STATUS_FAILED,
            },
            StatusCase {
                variant: DplErrStatus::Retrying,
                wire: "retrying",
                backend: backend_client::DeploymentErrorStatus::DEPLOYMENT_ERROR_STATUS_RETRYING,
            },
        ]
    }
}

status_enum_tests!(DplErrStatus, backend);

// ─── status enum tests ───────────────────────────────────────────────────────
impl StatusEnumFixture for DplStatus {
    type Backend = backend_client::DeploymentStatus;

    fn cases() -> Vec<StatusCase<Self>> {
        vec![
            StatusCase {
                variant: DplStatus::Drifted,
                wire: "drifted",
                backend: backend_client::DeploymentStatus::DEPLOYMENT_STATUS_DRIFTED,
            },
            StatusCase {
                variant: DplStatus::Staged,
                wire: "staged",
                backend: backend_client::DeploymentStatus::DEPLOYMENT_STATUS_STAGED,
            },
            StatusCase {
                variant: DplStatus::Queued,
                wire: "queued",
                backend: backend_client::DeploymentStatus::DEPLOYMENT_STATUS_QUEUED,
            },
            StatusCase {
                variant: DplStatus::Deployed,
                wire: "deployed",
                backend: backend_client::DeploymentStatus::DEPLOYMENT_STATUS_DEPLOYED,
            },
            StatusCase {
                variant: DplStatus::Removing,
                wire: "removing",
                backend: backend_client::DeploymentStatus::DEPLOYMENT_STATUS_REMOVING,
            },
            StatusCase {
                variant: DplStatus::Archived,
                wire: "archived",
                backend: backend_client::DeploymentStatus::DEPLOYMENT_STATUS_ARCHIVED,
            },
            StatusCase {
                variant: DplStatus::Failed,
                wire: "failed",
                backend: backend_client::DeploymentStatus::DEPLOYMENT_STATUS_FAILED,
            },
            StatusCase {
                variant: DplStatus::Retrying,
                wire: "retrying",
                backend: backend_client::DeploymentStatus::DEPLOYMENT_STATUS_RETRYING,
            },
        ]
    }
}

status_enum_tests!(DplStatus, backend);

#[test]
fn status_from_activity_and_error() {
    struct TestCase {
        activity_status: DplActivity,
        error_status: DplErrStatus,
        expected: DplStatus,
    }

    let test_cases = vec![
        TestCase {
            activity_status: DplActivity::Drifted,
            error_status: DplErrStatus::None,
            expected: DplStatus::Drifted,
        },
        TestCase {
            activity_status: DplActivity::Staged,
            error_status: DplErrStatus::None,
            expected: DplStatus::Staged,
        },
        TestCase {
            activity_status: DplActivity::Queued,
            error_status: DplErrStatus::None,
            expected: DplStatus::Queued,
        },
        TestCase {
            activity_status: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            expected: DplStatus::Deployed,
        },
        TestCase {
            activity_status: DplActivity::Removing,
            error_status: DplErrStatus::None,
            expected: DplStatus::Removing,
        },
        TestCase {
            activity_status: DplActivity::Archived,
            error_status: DplErrStatus::None,
            expected: DplStatus::Archived,
        },
        TestCase {
            activity_status: DplActivity::Deployed,
            error_status: DplErrStatus::Retrying,
            expected: DplStatus::Retrying,
        },
        TestCase {
            activity_status: DplActivity::Staged,
            error_status: DplErrStatus::Failed,
            expected: DplStatus::Failed,
        },
    ];

    for test_case in test_cases {
        let result =
            DplStatus::from_activity_and_error(&test_case.activity_status, &test_case.error_status);
        assert_eq!(result, test_case.expected);
    }
}
