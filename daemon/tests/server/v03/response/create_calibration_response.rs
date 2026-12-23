// internal crates
use super::*;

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
