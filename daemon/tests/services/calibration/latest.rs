//! Listing the latest calibrations that intake wrote through.

// internal crates
use crate::services::calibration::service_fixture::{params, Fixture};
use crate::test_utils::calibrations::received_at;
use miru_daemon::calibrations::{Filter, ReportMetadata};
use miru_daemon::models::InstanceFormat;
use miru_daemon::services::calibration::{self, CreateParams};
use miru_daemon::services::ServiceErr;

// external crates
use uuid::Uuid;

#[tokio::test]
async fn list_latest_includes_a_created_report() {
    let fixture = Fixture::new().await;
    let created = fixture.create(params()).await.unwrap();

    let latest = calibration::list_latest(&fixture.latest, &Filter::default()).await;

    let metadata = ReportMetadata {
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
    };
    assert_eq!(latest.unwrap(), [metadata]);
}

#[tokio::test]
async fn list_latest_applies_the_filter() {
    let fixture = Fixture::new().await;
    fixture.create(params()).await.unwrap();
    let leg = CreateParams {
        component: "leg".to_string(),
        ..params()
    };
    let created = fixture.create(leg).await.unwrap();
    let filter = Filter {
        legacy_component: vec!["leg".to_string()],
        ..Filter::default()
    };

    let latest = calibration::list_latest(&fixture.latest, &filter).await;

    let listed = latest.unwrap().into_iter();
    let ids: Vec<Uuid> = listed.map(|metadata| metadata.report_id).collect();
    assert_eq!(ids, [created.report_id]);
}

#[tokio::test]
async fn list_latest_fails_when_the_store_cannot_be_read() {
    let fixture = Fixture::new().await;
    fixture.corrupt_latest_index().await;

    let result = calibration::list_latest(&fixture.latest, &Filter::default()).await;

    let err = result.unwrap_err();
    assert!(matches!(err, ServiceErr::CalibrationsErr(_)), "{err:?}");
}
