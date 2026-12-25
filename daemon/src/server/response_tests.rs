// internal crates
use crate::server::response::*;

// external crates
use chrono::{Duration, TimeZone};

#[test]
fn secs_ago_if_set_is_none_at_the_epoch() {
    assert_eq!(secs_ago_if_set(DateTime::<Utc>::UNIX_EPOCH, now()), None);
}

#[test]
fn secs_ago_if_set_is_secs_ago_for_a_set_time() {
    let timestamp = now() - Duration::seconds(30);
    assert_eq!(secs_ago_if_set(timestamp, now()), Some(30));
}

#[test]
fn secs_ago_rounds_down() {
    let timestamp = now() - Duration::milliseconds(1_999);
    assert_eq!(secs_ago(timestamp, now()), 1);
}

#[test]
fn secs_ago_is_0_for_a_time_after_now() {
    let timestamp = now() + Duration::seconds(5);
    assert_eq!(secs_ago(timestamp, now()), 0);
}

#[test]
fn secs_until_rounds_up() {
    let timestamp = now() + Duration::milliseconds(1_500);
    assert_eq!(secs_until(timestamp, now()), 2);
}

#[test]
fn secs_until_is_1_for_less_than_a_second_left() {
    let timestamp = now() + Duration::milliseconds(1);
    assert_eq!(secs_until(timestamp, now()), 1);
}

#[test]
fn secs_until_is_0_at_now() {
    assert_eq!(secs_until(now(), now()), 0);
}

#[test]
fn secs_until_is_0_for_a_time_before_now() {
    let timestamp = now() - Duration::seconds(5);
    assert_eq!(secs_until(timestamp, now()), 0);
}

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 17, 12, 0, 0).unwrap()
}
