// internal crates
use super::*;

pub mod list_latest {
    use super::*;

    #[tokio::test]
    async fn success() {
        let mock = MockClient::default();
        mock.set_list_latest_calibrations(|| {
            Ok(CalibrationList {
                data: vec![calibration()],
                ..CalibrationList::default()
            })
        });

        let result = calibrations::list_latest(
            &mock,
            ListLatestParams {
                expansions: &[],
                pagination: &Page::default(),
                token: "test-token",
            },
        )
        .await
        .unwrap();

        let expected = CalibrationList {
            data: vec![calibration()],
            ..CalibrationList::default()
        };
        assert_eq!(result, expected);
        assert_eq!(
            mock.requests(),
            vec![CapturedRequest {
                call: Call::ListLatestCalibrations,
                method: reqwest::Method::GET,
                path: "/calibrations/latest".into(),
                url: "http://mock/calibrations/latest".into(),
                query: vec![("limit".into(), "10".into()), ("offset".into(), "0".into())],
                body: None,
                token: Some("test-token".into()),
            }]
        );
    }

    #[tokio::test]
    async fn with_expansions() {
        let mock = MockClient::default();

        calibrations::list_latest(
            &mock,
            ListLatestParams {
                expansions: &["reported_by", "total_count"],
                pagination: &Page::default(),
                token: "test-token",
            },
        )
        .await
        .unwrap();

        assert_eq!(
            mock.requests(),
            vec![CapturedRequest {
                call: Call::ListLatestCalibrations,
                method: reqwest::Method::GET,
                path: "/calibrations/latest".into(),
                url: "http://mock/calibrations/latest".into(),
                query: vec![
                    ("limit".into(), "10".into()),
                    ("offset".into(), "0".into()),
                    ("expand".into(), "reported_by".into()),
                    ("expand".into(), "total_count".into()),
                ],
                body: None,
                token: Some("test-token".into()),
            }]
        );
    }

    #[tokio::test]
    async fn error_propagates() {
        let mock = MockClient::default();
        mock.set_list_latest_calibrations(|| Err(app_err()));

        let result = calibrations::list_latest(
            &mock,
            ListLatestParams {
                expansions: &[],
                pagination: &Page::default(),
                token: "test-token",
            },
        )
        .await;

        assert!(matches!(result, Err(HTTPErr::MockErr(_))));
    }
}

pub mod list_all_latest {
    use super::*;

    #[tokio::test]
    async fn single_page() {
        let mock = MockClient::default();
        mock.set_list_latest_calibrations(|| {
            Ok(CalibrationList {
                data: vec![calibration()],
                ..CalibrationList::default()
            })
        });

        let result = list_all_latest(&mock).await.unwrap();

        assert_eq!(result, vec![calibration()]);
        assert_eq!(
            mock.requests(),
            vec![CapturedRequest {
                call: Call::ListLatestCalibrations,
                method: reqwest::Method::GET,
                path: "/calibrations/latest".into(),
                url: "http://mock/calibrations/latest".into(),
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
        mock.set_list_latest_calibrations(move || {
            let call_index = call_num.fetch_add(1, Ordering::SeqCst);
            Ok(CalibrationList {
                has_more: call_index == 0,
                data: vec![calibration_with_id(&format!("cal_{call_index}"))],
                ..CalibrationList::default()
            })
        });

        let result = list_all_latest(&mock).await.unwrap();

        assert_eq!(
            result,
            vec![calibration_with_id("cal_0"), calibration_with_id("cal_1")]
        );
        let base_req = CapturedRequest {
            call: Call::ListLatestCalibrations,
            method: reqwest::Method::GET,
            path: "/calibrations/latest".into(),
            url: "http://mock/calibrations/latest".into(),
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

        let result = list_all_latest(&mock).await.unwrap();

        assert_eq!(result, Vec::<Calibration>::new());
        assert_eq!(mock.call_count(Call::ListLatestCalibrations), 1);
    }

    #[tokio::test]
    async fn error_propagates() {
        let mock = MockClient::default();
        mock.set_list_latest_calibrations(|| Err(app_err()));

        let result = list_all_latest(&mock).await;

        assert!(matches!(result, Err(HTTPErr::MockErr(_))));
    }

    fn calibration_with_id(id: &str) -> Calibration {
        Calibration {
            id: id.to_string(),
            ..calibration()
        }
    }

    async fn list_all_latest(mock: &MockClient) -> Result<Vec<Calibration>, HTTPErr> {
        calibrations::list_all_latest(
            mock,
            ListAllLatestParams {
                expansions: &[],
                token: "test-token",
            },
        )
        .await
    }
}
