// internal crates
use crate::calibrations::{Filter, Invalidation, LatestStore, ReportMetadata, Uploader};
use crate::services::errors::{InvalidReasonErr, LatestCalibrationNotFoundErr, ServiceErr};
use crate::trace;

// external crates
use chrono::{DateTime, Utc};
use uuid::Uuid;

// The longest reason the control plane accepts.
const MAX_REASON_CHARS: usize = 512;

/// What a device app asks to invalidate, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct InvalidateParams {
    /// The flat component, which the latest calibrations are keyed by.
    pub component: String,
    /// When set, the component's latest calibration must be this report.
    pub report_id: Option<Uuid>,
    pub reason: String,
}

pub async fn invalidate(
    cal_uploader: &Uploader,
    latest_cals: &LatestStore,
    params: InvalidateParams,
    now: DateTime<Utc>,
) -> Result<ReportMetadata, ServiceErr> {
    verify_reason(&params.reason)?;
    let entry = resolve_latest_entry(latest_cals, params.component, params.report_id).await?;
    if entry.invalidated_at.is_some() {
        return Ok(entry);
    }
    let invalidation = Invalidation {
        report_id: entry.report_id,
        invalidated_at: now,
        reason: params.reason,
    };
    cal_uploader.invalidate(invalidation).await?;
    Ok(ReportMetadata {
        invalidated_at: Some(now),
        ..entry
    })
}

// The device must never keep an invalidation the control plane would refuse.
fn verify_reason(reason: &str) -> Result<(), InvalidReasonErr> {
    if !reason.trim().is_empty() && reason.chars().count() <= MAX_REASON_CHARS {
        return Ok(());
    }
    Err(InvalidReasonErr {
        max_chars: MAX_REASON_CHARS,
        trace: trace!(),
    })
}

async fn resolve_latest_entry(
    latest_cals: &LatestStore,
    component: String,
    report_id: Option<Uuid>,
) -> Result<ReportMetadata, ServiceErr> {
    let filter = Filter {
        component: vec![component.clone()],
        ..Filter::default()
    };
    match latest_cals.list(&filter).await?.pop() {
        Some(entry) if report_id.is_none_or(|id| id == entry.report_id) => Ok(entry),
        _ => Err(LatestCalibrationNotFoundErr {
            component,
            trace: trace!(),
        }
        .into()),
    }
}

#[cfg(test)]
#[path = "invalidate_tests.rs"]
mod tests;
