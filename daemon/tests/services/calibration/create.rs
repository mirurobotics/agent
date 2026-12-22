//! Calibration intake: stamping a report and handing it to the calibration uploader.

// internal crates
use crate::mocks::calibration_sender::Step;
use crate::services::calibration::service_fixture::{params, Fixture};
use crate::test_utils::calibrations::received_at;
use miru_daemon::calibrations::{latest, CalibrationsErr, Report, ReportMetadata, UploaderOptions};
use miru_daemon::models::{DplActivity, InstanceFormat};
use miru_daemon::services::ServiceErr;

// external crates
use tokio::sync::oneshot;

#[tokio::test]
async fn queues_the_report_stamped_with_its_id_and_the_time() {
    let mut fixture = Fixture::new().await;

    let created = fixture.create(params()).await.unwrap();

    assert_eq!(created.reported_at, received_at());
    let expected = Report {
        metadata: ReportMetadata {
            report_id: created.report_id,
            component: "arm".to_string(),
            format: InstanceFormat::Yaml,
            role: Some("left".to_string()),
            aspect: Some("pose".to_string()),
            serial_number: Some("SN-1".to_string()),
            reported_by: Some("Ada Lovelace".to_string()),
            deployment_id: None,
            reported_at: received_at(),
            invalidated_at: None,
        },
        data: params().data,
    };
    assert_eq!(fixture.uploaded_report().await, expected);
}

#[tokio::test]
async fn stamps_the_deployed_deployment() {
    let mut fixture = Fixture::new().await;
    fixture.deploy("dpl_0", DplActivity::Archived).await;
    fixture.deploy("dpl_1", DplActivity::Deployed).await;

    fixture.create(params()).await.unwrap();

    let uploaded = fixture.uploaded_report().await;
    assert_eq!(uploaded.metadata.deployment_id.as_deref(), Some("dpl_1"));
}

#[tokio::test]
async fn stamps_no_deployment_when_none_is_deployed() {
    let mut fixture = Fixture::new().await;
    fixture.deploy("dpl_0", DplActivity::Queued).await;

    fixture.create(params()).await.unwrap();

    assert_eq!(fixture.uploaded_report().await.metadata.deployment_id, None);
}

#[tokio::test]
async fn a_deployments_cache_error_queues_nothing() {
    let fixture = Fixture::new().await;
    // lint:allow(funccomment) — the hang keeps a wrongly queued report in flight, so `num_queued_uploads` counts it
    let (_hold, hang) = oneshot::channel();
    fixture.sender.push(Step::Hang(hang));
    fixture.deployments.shutdown().await.unwrap();

    let err = fixture.create(params()).await.unwrap_err();

    assert!(matches!(err, ServiceErr::DiskErr(_)), "{err:?}");
    assert_eq!(fixture.cal_uploader.num_queued_uploads().await.unwrap(), 0);
}

#[tokio::test]
async fn a_cal_uploader_rejection_fails_intake() {
    let options = UploaderOptions {
        max_report_bytes: 100,
        ..UploaderOptions::default()
    };
    let fixture = Fixture::with_options(options, latest::DEFAULT_CAPACITY).await;
    let mut big = params();
    big.data = "x".repeat(200);

    let err = fixture.create(big).await.unwrap_err();

    assert!(
        matches!(
            err,
            ServiceErr::CalibrationsErr(CalibrationsErr::TooLargeErr(_))
        ),
        "{err:?}"
    );
}

#[tokio::test]
async fn an_oversized_report_is_too_large_with_a_full_store() {
    let options = UploaderOptions {
        max_report_bytes: 100,
        ..UploaderOptions::default()
    };
    let fixture = Fixture::with_options(options, 0).await;
    let mut big = params();
    big.data = "x".repeat(200);

    let err = fixture.create(big).await.unwrap_err();

    assert!(
        matches!(
            err,
            ServiceErr::CalibrationsErr(CalibrationsErr::TooLargeErr(_))
        ),
        "{err:?}"
    );
}

#[tokio::test]
async fn a_full_latest_store_fails_intake() {
    let fixture = Fixture::with_options(UploaderOptions::default(), 0).await;
    // lint:allow(funccomment) — the hang keeps a report that isn't rolled back in flight, so `num_queued_uploads` counts it
    let (_hold, hang) = oneshot::channel();
    fixture.sender.push(Step::Hang(hang));

    let err = fixture.create(params()).await.unwrap_err();

    assert!(
        matches!(
            err,
            ServiceErr::CalibrationsErr(CalibrationsErr::StoreFullErr(_))
        ),
        "{err:?}"
    );
    assert_eq!(fixture.cal_uploader.num_queued_uploads().await.unwrap(), 0);
}
