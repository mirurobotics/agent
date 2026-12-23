// internal crates
use super::*;

#[test]
fn update_empty() {
    let initial = Deployment::default();
    let expected = initial.clone();
    let mut actual = initial;
    actual.patch(Updates::empty());
    assert_eq!(expected, actual);
}

#[test]
fn update_all() {
    let initial = Deployment::default();
    let now = Utc::now();
    let updates = Updates {
        activity_status: Some(DplActivity::Deployed),
        error_status: Some(DplErrStatus::Retrying),
        attempts: Some(5),
        cooldown: Some(TimeDelta::seconds(120)),
        deployed_at: Some(now),
        archived_at: Some(now),
    };
    let mut actual = initial.clone();
    actual.patch(updates);

    let diff = (actual.cooldown_ends_at - Utc::now()).num_seconds();
    assert!((diff - 120).abs() < 2, "cooldown should be ~120s from now");

    let expected = Deployment {
        activity_status: DplActivity::Deployed,
        error_status: DplErrStatus::Retrying,
        attempts: 5,
        cooldown_ends_at: actual.cooldown_ends_at,
        deployed_at: Some(now),
        archived_at: Some(now),
        ..initial
    };
    assert_eq!(actual, expected);
}

#[test]
fn update_partial() {
    let initial = Deployment {
        activity_status: DplActivity::Queued,
        error_status: DplErrStatus::None,
        attempts: 3,
        ..Default::default()
    };
    let updates = Updates {
        activity_status: Some(DplActivity::Deployed),
        ..Updates::empty()
    };
    let mut actual = initial.clone();
    actual.patch(updates);

    let expected = Deployment {
        activity_status: DplActivity::Deployed,
        ..initial
    };
    assert_eq!(actual, expected);
}

#[test]
fn updates_empty() {
    let actual = Updates::empty();
    let expected = Updates {
        activity_status: None,
        error_status: None,
        attempts: None,
        cooldown: None,
        deployed_at: None,
        archived_at: None,
    };
    assert_eq!(actual, expected);
}
