// internal crates
use crate::disk;
use crate::filesys::Overwrite;
use crate::http;
use crate::models;
use crate::sync::{bounded_requests::run_bounded, errors::*};
use backend_api::models::UpdateDeploymentRequest;

// external crates
use tracing::debug;

pub(super) async fn push_deployments<HTTPClientT: http::ClientI>(
    http_client: &HTTPClientT,
    storage: &disk::Deployments,
    token: &str,
) -> Result<(), SyncErr> {
    let dirty_entries = storage.get_dirty_entries().await?;
    debug!("found {} dirty deployments to push", dirty_entries.len(),);

    run_bounded(dirty_entries, |entry| {
        push_deployment(http_client, storage, entry.value, token)
    })
    .await
}

async fn push_deployment<HTTPClientT: http::ClientI>(
    http_client: &HTTPClientT,
    storage: &disk::Deployments,
    deployment: models::Deployment,
    token: &str,
) -> Result<(), SyncErr> {
    let activity = Some((&deployment.activity_status).into());
    let error_status = Some((&deployment.error_status).into());
    let payload = UpdateDeploymentRequest {
        activity_status: activity,
        error_status,
        deployed_at: deployment
            .deployed_at
            .map(|timestamp| timestamp.to_rfc3339()),
        archived_at: deployment
            .archived_at
            .map(|timestamp| timestamp.to_rfc3339()),
    };

    debug!(
        "pushing deployment '{}' updates to server: {:?}",
        deployment.id, payload
    );

    http::with_retry(|| {
        let params = http::deployments::UpdateParams {
            id: &deployment.id,
            updates: &payload,
            token,
        };
        http::deployments::update(http_client, params)
    })
    .await?;

    storage
        .write(
            deployment.id.clone(),
            deployment,
            |_, _| false,
            Overwrite::Allow,
        )
        .await
        .map_err(SyncErr::from)
}
