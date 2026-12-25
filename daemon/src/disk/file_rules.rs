// internal crates
use crate::cache;
use crate::disk::{Deployments, Releases};
use crate::models;

pub type FileRules = cache::FileCache<models::FileRuleID, models::FileRule>;

#[derive(Debug)]
pub struct DeployedFileRules {
    pub deployment: models::Deployment,
    pub rules: Vec<models::FileRule>,
}

pub async fn file_rules_for_deployed(
    deployments: &Deployments,
    releases: &Releases,
    file_rules: &FileRules,
) -> Result<Option<DeployedFileRules>, super::DiskErr> {
    match super::deployments::find_deployed(deployments).await? {
        Some(deployment) => {
            let rules = file_rules_for_deployment(releases, file_rules, &deployment).await?;
            Ok(Some(DeployedFileRules { deployment, rules }))
        }
        None => Ok(None),
    }
}

pub async fn file_rules_for_deployment(
    releases: &super::Releases,
    file_rules: &FileRules,
    deployment: &models::Deployment,
) -> Result<Vec<models::FileRule>, super::DiskErr> {
    let release = releases.read(deployment.release_id.clone()).await?;
    let mut rules = Vec::new();
    for rule_id in &release.file_rule_ids {
        rules.push(file_rules.read(rule_id.clone()).await?);
    }
    Ok(rules)
}

#[cfg(test)]
#[path = "file_rules_tests.rs"]
mod tests;
