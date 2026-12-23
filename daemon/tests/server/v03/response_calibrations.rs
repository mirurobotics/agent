// internal crates
use super::*;
use miru_daemon::calibrations::ReportMetadata;
use miru_daemon::models::InstanceFormat;
use miru_daemon::server::v03::response::latest_calibrations;

#[test]
fn converts_created() {
    let now = fixed_time();
    let report_id = Uuid::new_v4();
    let created = Created {
        report_id,
        reported_at: now,
    };

    let expected = openapi::CreateCalibrationResponse {
        report_id,
        reported_at: now.to_rfc3339(),
    };

    let sdk: openapi::CreateCalibrationResponse = (&created).into();
    assert_eq!(sdk, expected);
}

#[test]
fn converts_report_metadata() {
    let report_id = Uuid::new_v4();
    let metadata = metadata(report_id);

    let expected = openapi::Calibration {
        object: openapi::calibration::Object::Calibration,
        report_id,
        component: "arm-left".into(),
        serial_number: Some("SN-1".into()),
        reported_by: Some("Ada Lovelace".into()),
        reported_at: fixed_time().to_rfc3339(),
        invalidated_at: None,
    };

    let sdk: openapi::Calibration = (&metadata).into();
    assert_eq!(sdk, expected);
}

#[test]
fn converts_invalidated_at() {
    let invalidated_at = fixed_time() + Duration::hours(1);
    let metadata = ReportMetadata {
        invalidated_at: Some(invalidated_at),
        ..metadata(Uuid::new_v4())
    };

    let sdk: openapi::Calibration = (&metadata).into();
    assert_eq!(sdk.invalidated_at, Some(invalidated_at.to_rfc3339()));
}

#[test]
fn converts_latest_calibrations_in_order() {
    let (first, second) = (Uuid::new_v4(), Uuid::new_v4());

    let response = latest_calibrations(&[metadata(first), metadata(second)]);

    let calibrations = response.calibrations;
    let ids: Vec<Uuid> = calibrations
        .iter()
        .map(|calibration| calibration.report_id)
        .collect();
    assert_eq!(ids, [first, second]);
}

fn metadata(report_id: Uuid) -> ReportMetadata {
    ReportMetadata {
        report_id,
        component: "arm".into(),
        format: InstanceFormat::Yaml,
        role: Some("left".into()),
        aspect: None,
        serial_number: Some("SN-1".into()),
        reported_by: Some("Ada Lovelace".into()),
        deployment_id: Some("dpl_1".into()),
        reported_at: fixed_time(),
        invalidated_at: None,
    }
}
