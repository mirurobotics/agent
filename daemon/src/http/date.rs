//! Reading the server's time from the HTTP `Date` and `Age` response headers.

// external crates
use chrono::{DateTime, TimeDelta, Utc};

/// The `Date` header plus `Age`, which says how long ago a cached response was stamped.
pub fn server_time(date: &str, age: Option<&str>) -> Option<DateTime<Utc>> {
    let date = parse_http_date(date)?;
    let age = age.and_then(parse_age).unwrap_or_default();
    Some(
        date.checked_add_signed(age)
            .unwrap_or(DateTime::<Utc>::MAX_UTC),
    )
}

/// Parses an IMF-fixdate, e.g. `Tue, 20 Oct 2026 02:58:04 GMT`.
pub fn parse_http_date(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc2822(value.trim())
        .ok()
        .map(|timestamp| timestamp.with_timezone(&Utc))
}

/// How many seconds a cache held the response before serving it.
pub fn parse_age(value: &str) -> Option<TimeDelta> {
    let secs: i64 = value.trim().parse().ok()?;
    if secs < 0 {
        return None;
    }
    TimeDelta::try_seconds(secs)
}
