// internal crates
use crate::calibrations::{Filter, LatestStore, ReportMetadata};
use crate::services::errors::ServiceErr;

/// Answers from the device's store and never calls the control plane.
pub async fn list_latest(
    store: &LatestStore,
    filter: &Filter,
) -> Result<Vec<ReportMetadata>, ServiceErr> {
    Ok(store.list(filter).await?)
}
