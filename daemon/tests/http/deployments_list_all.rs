// internal crates
use super::*;

#[tokio::test]
async fn single_page() {
    let mock = MockClient::default();
    mock.set_list_all_deployments(move || {
        Ok(vec![BackendDeployment {
            id: "dep_1".to_string(),
            ..BackendDeployment::default()
        }])
    });

    let result = deployments::list_all(
        &mock,
        ListAllParams {
            activity_status: &[],
            expansions: &[],
            token: "test-token",
        },
    )
    .await
    .unwrap();

    let expected = vec![BackendDeployment {
        id: "dep_1".to_string(),
        ..BackendDeployment::default()
    }];
    assert_eq!(result, expected);
    assert_eq!(mock.call_count(Call::ListDeployments), 1);
    assert_eq!(
        mock.requests(),
        vec![CapturedRequest {
            call: Call::ListDeployments,
            method: reqwest::Method::GET,
            path: "/deployments".into(),
            url: "http://mock/deployments".into(),
            query: vec![
                ("limit".into(), "100".into()),
                ("offset".into(), "0".into()),
            ],
            body: None,
            token: Some("test-token".into()),
        }]
    );
}

#[tokio::test]
async fn multi_page_pagination() {
    let mock = MockClient::default();
    let call_num = AtomicUsize::new(0);
    mock.set_list_deployments_page(move || {
        let call_index = call_num.fetch_add(1, Ordering::SeqCst);
        if call_index == 0 {
            Ok(DeploymentList {
                has_more: true,
                data: vec![BackendDeployment {
                    id: "dep_1".to_string(),
                    ..BackendDeployment::default()
                }],
                ..DeploymentList::default()
            })
        } else {
            Ok(DeploymentList {
                has_more: false,
                data: vec![BackendDeployment {
                    id: "dep_2".to_string(),
                    ..BackendDeployment::default()
                }],
                ..DeploymentList::default()
            })
        }
    });

    let result = deployments::list_all(
        &mock,
        ListAllParams {
            activity_status: &[],
            expansions: &[],
            token: "test-token",
        },
    )
    .await
    .unwrap();

    let expected = vec![
        BackendDeployment {
            id: "dep_1".to_string(),
            ..BackendDeployment::default()
        },
        BackendDeployment {
            id: "dep_2".to_string(),
            ..BackendDeployment::default()
        },
    ];
    assert_eq!(result, expected);
    assert_eq!(mock.call_count(Call::ListDeployments), 2);

    let base_req = CapturedRequest {
        call: Call::ListDeployments,
        method: reqwest::Method::GET,
        path: "/deployments".into(),
        url: "http://mock/deployments".into(),
        query: vec![
            ("limit".into(), "100".into()),
            ("offset".into(), "0".into()),
        ],
        body: None,
        token: Some("test-token".into()),
    };
    assert_eq!(
        mock.requests(),
        vec![
            base_req.clone(),
            CapturedRequest {
                query: vec![
                    ("limit".into(), "100".into()),
                    ("offset".into(), "100".into()),
                ],
                ..base_req
            },
        ]
    );
}

#[tokio::test]
async fn empty_result() {
    let mock = MockClient::default();

    let result = deployments::list_all(
        &mock,
        ListAllParams {
            activity_status: &[],
            expansions: &[],
            token: "test-token",
        },
    )
    .await
    .unwrap();

    let expected: Vec<BackendDeployment> = vec![];
    assert_eq!(result, expected);
    assert_eq!(mock.call_count(Call::ListDeployments), 1);
}

#[tokio::test]
async fn error_propagates() {
    let mock = MockClient::default();
    mock.set_list_all_deployments(|| Err(app_err()));

    let result = deployments::list_all(
        &mock,
        ListAllParams {
            activity_status: &[],
            expansions: &[],
            token: "test-token",
        },
    )
    .await;

    assert!(matches!(result, Err(HTTPErr::MockErr(_))));
}
