// internal crates
use crate::test_utils::calibrations::reported;
use miru_daemon::calibrations::ReportMetadata;

// external crates
use chrono::TimeDelta;
use uuid::Uuid;

// ============================ IS AS NEW AS ============================ //
#[test]
fn is_as_new_as_its_keys_equal_or_earlier_report() {
    let arm = reported("arm", None, None);

    for secs in [0, 1] {
        assert!(reported_after(&arm, secs).is_as_new_as(&arm), "{secs}");
    }
}

#[test]
fn is_not_as_new_as_a_later_report_for_its_key() {
    let arm = reported("arm", None, None);

    assert!(!reported_after(&arm, -1).is_as_new_as(&arm));
}

#[test]
fn is_not_as_new_as_a_report_for_another_key() {
    let arm = reported("arm", None, None);
    let others = [
        reported("leg", None, None),
        reported("arm", Some("left"), None),
        reported("arm", None, Some("pose")),
    ];

    for other in &others {
        let later = ReportMetadata {
            reported_at: arm.reported_at + TimeDelta::seconds(1),
            ..other.clone()
        };
        assert!(!later.is_as_new_as(&arm), "{other:?}");
    }
}

fn reported_after(metadata: &ReportMetadata, secs: i64) -> ReportMetadata {
    ReportMetadata {
        report_id: Uuid::new_v4(),
        reported_at: metadata.reported_at + TimeDelta::seconds(secs),
        ..metadata.clone()
    }
}

// ================================ KEY ================================= //
#[test]
fn key_joins_the_parts_it_has() {
    let cases = [
        (reported("arm", None, None), "arm"),
        (reported("arm", Some("left"), None), "arm-left"),
        (reported("arm", None, Some("pose")), "arm-pose"),
        (reported("arm", Some("left"), Some("pose")), "arm-left-pose"),
        (reported("arm", Some(""), Some("pose")), "arm-pose"),
        (reported("arm", Some("left"), Some("")), "arm-left"),
        (reported("", Some("left"), Some("pose")), "left-pose"),
    ];

    for (metadata, want) in cases {
        assert_eq!(metadata.key(), want, "{metadata:?}");
    }
}
