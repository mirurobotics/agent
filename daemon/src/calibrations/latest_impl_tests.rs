// internal crates
use crate::calibrations::latest_impl::{
    check_capacity, matches, not_found, removed_duplicates, take_entry, Index,
};
use crate::test_utils::calibrations::reported;
use miru_daemon::calibrations::ReportMetadata;
use miru_daemon::models::InstanceFormat;

// external crates
use chrono::TimeDelta;
use uuid::Uuid;

struct DuplicateKeys {
    split: ReportMetadata,
    joined: ReportMetadata,
}

// ============================ TAKE ENTRY ============================ //
#[test]
fn take_entry_removes_the_entry_with_the_same_key() {
    let arm = reported("arm", None, None);
    let left_arm = reported("arm", Some("left"), None);
    let mut index: Index = vec![left_arm.clone(), arm.clone()];

    let taken = take_entry(&mut index, &same_key(&arm));

    assert_eq!(taken, Some(arm), "should match more than the component");
    assert_eq!(index, [left_arm]);
}

#[test]
fn take_entry_removes_another_split_of_the_key() {
    let keys = duplicate_keys();
    let leg = reported("leg", None, None);
    let mut index: Index = vec![keys.split.clone(), leg.clone()];

    let taken = take_entry(&mut index, &keys.joined);

    assert_eq!(taken, Some(keys.split));
    assert_eq!(index, [leg]);
}

#[test]
fn take_entry_leaves_the_index_for_a_new_key() {
    let arm = reported("arm", None, None);
    let mut index: Index = vec![arm.clone()];

    let taken = take_entry(&mut index, &reported("leg", None, None));

    assert_eq!(taken, None);
    assert_eq!(index, [arm]);
}

// ========================== REMOVED DUPLICATES ========================== //
#[test]
fn removed_duplicates_keeps_newer_split_any_order() {
    let keys = duplicate_keys();
    let orders = [
        vec![keys.split.clone(), keys.joined.clone()],
        vec![keys.joined.clone(), keys.split.clone()],
    ];

    for index in orders {
        assert_eq!(
            removed_duplicates(index),
            std::slice::from_ref(&keys.joined)
        );
    }
}

#[test]
fn removed_duplicates_keeps_the_first_listed_on_a_tie() {
    let keys = duplicate_keys();
    let tied = ReportMetadata {
        reported_at: keys.split.reported_at,
        ..keys.joined
    };
    let cases = [
        (vec![tied.clone(), keys.split.clone()], &tied),
        (vec![keys.split.clone(), tied.clone()], &keys.split),
    ];

    for (index, first) in cases {
        assert_eq!(removed_duplicates(index), std::slice::from_ref(first));
    }
}

// ============================== MATCHES ============================= //
#[test]
fn matches_listed_values_or_any_for_an_empty_list() {
    type Slug = Option<&'static str>;
    let cases: [(&[Slug], Slug, bool); 5] = [
        (&[], Some("left"), true),
        (&[Some("left"), Some("right")], Some("left"), true),
        (&[Some("right")], Some("left"), false),
        (&[None], None, true),
        (&[None], Some("left"), false),
    ];

    for (values, value, want) in cases {
        assert_eq!(matches(values, &value), want, "{values:?} {value:?}");
    }
}

// ========================== CHECK CAPACITY ========================== //
#[test]
fn check_capacity_rejects_new_key_when_store_full() {
    let cases = [
        (0, 1, true),
        (1, 2, true),
        (1, 1, false),
        (2, 1, false),
        (0, 0, false),
    ];

    for (size, capacity, accepted) in cases {
        let result = check_capacity(size, capacity);
        assert_eq!(result.is_ok(), accepted, "{size}/{capacity}");
    }
}

#[test]
fn check_capacity_names_the_capacity() {
    let err = check_capacity(2, 1).unwrap_err();

    assert_eq!(
        err.to_string(),
        "latest calibrations store is full (1 keys)"
    );
}

// ============================ NOT FOUND ============================= //
#[test]
fn not_found_names_the_report() {
    let report_id = Uuid::new_v4();

    let err = not_found(report_id);

    let want = format!("no latest calibration has report id {report_id}");
    assert_eq!(err.to_string(), want);
}

fn duplicate_keys() -> DuplicateKeys {
    let split = reported("arm", Some("left"), None);
    let joined = ReportMetadata {
        component: "arm-left".to_string(),
        role: None,
        ..same_key(&split)
    };
    DuplicateKeys { split, joined }
}

fn same_key(metadata: &ReportMetadata) -> ReportMetadata {
    ReportMetadata {
        report_id: Uuid::new_v4(),
        format: InstanceFormat::Yaml,
        serial_number: Some("other".to_string()),
        reported_by: Some("other".to_string()),
        deployment_id: Some("other".to_string()),
        reported_at: metadata.reported_at + TimeDelta::seconds(1),
        ..metadata.clone()
    }
}
