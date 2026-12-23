// standard crates
use std::sync::atomic::{AtomicUsize, Ordering};

// internal crates
use crate::mocks::http_client::{app_err, Call, CapturedRequest, MockClient};
use backend_api::models::{
    Deployment as BackendDeployment, DeploymentActivityStatus, DeploymentList,
    UpdateDeploymentRequest,
};
use miru_daemon::http::deployments::{self, ListAllParams, ListParams, UpdateParams};
use miru_daemon::http::query::Page;
use miru_daemon::http::HTTPErr;

pub mod list {
    use super::*;

    #[tokio::test]
    async fn success() {
        let mock = MockClient::default();
        mock.set_list_all_deployments(move || {
            Ok(vec![BackendDeployment {
                id: "dep_1".to_string(),
                ..BackendDeployment::default()
            }])
        });

        let result = deployments::list(
            &mock,
            ListParams {
                activity_status: &[],
                expansions: &[],
                pagination: &Page::default(),
                token: "test-token",
            },
        )
        .await
        .unwrap();

        let expected = DeploymentList {
            total_count: Some(1),
            data: vec![BackendDeployment {
                id: "dep_1".to_string(),
                ..BackendDeployment::default()
            }],
            ..DeploymentList::default()
        };
        assert_eq!(result, expected);
        assert_eq!(mock.call_count(Call::ListDeployments), 1);
        assert_eq!(
            mock.requests(),
            vec![CapturedRequest {
                call: Call::ListDeployments,
                method: reqwest::Method::GET,
                path: "/deployments".into(),
                url: "http://mock/deployments".into(),
                query: vec![("limit".into(), "10".into()), ("offset".into(), "0".into()),],
                body: None,
                token: Some("test-token".into()),
            }]
        );
    }

    #[tokio::test]
    async fn with_activity_status_filter() {
        let mock = MockClient::default();

        deployments::list(
            &mock,
            ListParams {
                activity_status: &[
                    DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_QUEUED,
                    DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_DEPLOYED,
                ],
                expansions: &[],
                pagination: &Page::default(),
                token: "test-token",
            },
        )
        .await
        .unwrap();

        assert_eq!(
            mock.requests(),
            vec![CapturedRequest {
                call: Call::ListDeployments,
                method: reqwest::Method::GET,
                path: "/deployments".into(),
                url: "http://mock/deployments".into(),
                query: vec![
                    ("limit".into(), "10".into()),
                    ("offset".into(), "0".into()),
                    ("activity_status".into(), "queued|deployed".into()),
                ],
                body: None,
                token: Some("test-token".into()),
            }]
        );
    }

    #[tokio::test]
    async fn with_expansions() {
        let mock = MockClient::default();

        deployments::list(
            &mock,
            ListParams {
                activity_status: &[],
                expansions: &["release", "config_instances"],
                pagination: &Page::default(),
                token: "test-token",
            },
        )
        .await
        .unwrap();

        assert_eq!(
            mock.requests(),
            vec![CapturedRequest {
                call: Call::ListDeployments,
                method: reqwest::Method::GET,
                path: "/deployments".into(),
                url: "http://mock/deployments".into(),
                query: vec![
                    ("limit".into(), "10".into()),
                    ("offset".into(), "0".into()),
                    ("expand".into(), "release".into()),
                    ("expand".into(), "config_instances".into()),
                ],
                body: None,
                token: Some("test-token".into()),
            }]
        );
    }

    #[tokio::test]
    async fn error_propagates() {
        let mock = MockClient::default();
        mock.set_list_all_deployments(|| Err(app_err()));

        let result = deployments::list(
            &mock,
            ListParams {
                activity_status: &[],
                expansions: &[],
                pagination: &Page::default(),
                token: "test-token",
            },
        )
        .await;

        assert!(matches!(result, Err(HTTPErr::MockErr(_))));
    }
}

#[path = "deployments_list_all.rs"]
pub mod list_all;

pub mod update {
    use super::*;

    #[tokio::test]
    async fn success() {
        let mock = MockClient::default();
        mock.set_update_deployment(|| {
            Ok(BackendDeployment {
                id: "dep_1".to_string(),
                ..BackendDeployment::default()
            })
        });

        let updates = UpdateDeploymentRequest {
            activity_status: Some(DeploymentActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_DEPLOYED),
            ..UpdateDeploymentRequest::default()
        };
        let expected_body = serde_json::to_string(&updates).unwrap();

        let result = deployments::update(
            &mock,
            UpdateParams {
                id: "dep_1",
                updates: &updates,
                token: "test-token",
            },
        )
        .await
        .unwrap();

        let expected = BackendDeployment {
            id: "dep_1".to_string(),
            ..BackendDeployment::default()
        };
        assert_eq!(result, expected);
        assert_eq!(mock.call_count(Call::UpdateDeployment), 1);
        assert_eq!(
            mock.requests(),
            vec![CapturedRequest {
                call: Call::UpdateDeployment,
                method: reqwest::Method::PATCH,
                path: "/deployments/dep_1".into(),
                url: "http://mock/deployments/dep_1".into(),
                query: vec![],
                body: Some(expected_body),
                token: Some("test-token".into()),
            }]
        );
    }

    #[tokio::test]
    async fn error_propagates() {
        let mock = MockClient::default();
        mock.set_update_deployment(|| Err(app_err()));

        let updates = UpdateDeploymentRequest::default();
        let result = deployments::update(
            &mock,
            UpdateParams {
                id: "dep_1",
                updates: &updates,
                token: "test-token",
            },
        )
        .await;

        assert!(matches!(result, Err(HTTPErr::MockErr(_))));
    }
}
