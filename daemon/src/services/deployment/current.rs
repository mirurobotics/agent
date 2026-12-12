// internal crates
use crate::disk;
use crate::models;
use crate::services::errors::{CurrentDeploymentNotFoundErr, ServiceErr};
use crate::trace;

pub async fn get_current(
    deployments: &disk::Deployments,
) -> Result<models::Deployment, ServiceErr> {
    let dpl = disk::deployments::find_deployed(deployments)
        .await?
        .ok_or_else(|| CurrentDeploymentNotFoundErr { trace: trace!() })?;
    Ok(dpl)
}
