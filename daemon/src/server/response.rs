// internal crates
use crate::services::calibration;

// external crates
use axum::{
    http::{header, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};

pub fn calibration_content(content: calibration::Content) -> Response {
    let filename = match content.format.file_ext() {
        Some(ext) => format!("{}.{ext}", content.report_id),
        None => content.report_id.to_string(),
    };
    let disposition = format!("inline; filename=\"{filename}\"");
    let headers = [
        (
            header::CONTENT_TYPE,
            content.format.media_type().to_string(),
        ),
        (header::CONTENT_DISPOSITION, disposition),
    ];
    (StatusCode::OK, headers, content.data).into_response()
}

pub(crate) fn secs_ago_if_set(timestamp: DateTime<Utc>, now: DateTime<Utc>) -> Option<i64> {
    (timestamp != DateTime::<Utc>::UNIX_EPOCH).then(|| secs_ago(timestamp, now))
}

pub(crate) fn secs_ago(timestamp: DateTime<Utc>, now: DateTime<Utc>) -> i64 {
    (now - timestamp).num_seconds().max(0)
}

pub(crate) fn secs_until(timestamp: DateTime<Utc>, now: DateTime<Utc>) -> i64 {
    if timestamp <= now {
        return 0;
    }
    let remaining = timestamp - now;
    remaining.num_seconds() + i64::from(remaining.subsec_nanos() > 0)
}

#[cfg(test)]
#[path = "response_tests.rs"]
mod tests;
