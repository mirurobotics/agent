// internal crates
use crate::cache;
use crate::disk;
use crate::models;
use crate::services::errors::ServiceErr;
use crate::trace;

pub async fn get_current(
    deployments: &disk::Deployments,
) -> Result<models::Deployment, ServiceErr> {
    match disk::deployments::find_deployed(deployments).await? {
        Some(dpl) => Ok(dpl),
        None => Err(
            cache::CacheErr::CacheElementNotFound(cache::errors::CacheElementNotFound {
                msg: "Unable to find cache entry with filter: 'deployed'".to_string(),
                trace: trace!(),
            })
            .into(),
        ),
    }
}
