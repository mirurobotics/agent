// internal crates
use crate::disk;
use crate::filesys;
use crate::models;
use crate::services::{
    backend::BackendFetcher,
    errors::{FileRulesNotExpandedErr, ServiceErr},
};
use backend_api::models as backend_client;

// external crates
use tracing::error;

pub async fn get<B: BackendFetcher>(
    releases: &disk::Releases,
    file_rules: &disk::FileRules,
    backend: &B,
    id: String,
) -> Result<models::Release, ServiceErr> {
    let cached = releases.read_optional(id.clone()).await?;
    if let Some(rls) = cached {
        return Ok(rls);
    }
    let mut backend_rls = backend.fetch_release(&id).await?;
    let bknd_file_rules = backend_rls.file_rules.take().ok_or_else(|| {
        ServiceErr::FileRulesNotExpanded(FileRulesNotExpandedErr {
            release_id: id.clone(),
        })
    })?;
    let file_rule_ids: Vec<models::FileRuleID> =
        bknd_file_rules.iter().map(|rule| rule.id.clone()).collect();
    let storage_rls = models::Release::from_backend(backend_rls, file_rule_ids);
    // A failed rule write is logged and does not block caching the release; sync
    // backfills missing rule bodies for active deployments.
    cache_file_rules(file_rules, bknd_file_rules).await;
    cache_release(releases, storage_rls.clone()).await;
    Ok(storage_rls)
}

async fn cache_file_rules(file_rules: &disk::FileRules, rules: Vec<backend_client::BaseFileRule>) {
    for rule in rules {
        let rule = models::FileRule::from(rule);
        let id = rule.id.clone();
        if let Err(err) = file_rules
            .write_if_absent(id.clone(), rule, |_, _| false)
            .await
        {
            error!("failed to cache file rule {id}: {err}");
        }
    }
}

async fn cache_release(releases: &disk::Releases, storage_rls: models::Release) {
    let id = storage_rls.id.clone();
    if let Err(err) = releases
        .write(
            id.clone(),
            storage_rls,
            |_, _| false,
            filesys::Overwrite::Allow,
        )
        .await
    {
        error!("failed to cache release {id}: {err}");
    }
}
