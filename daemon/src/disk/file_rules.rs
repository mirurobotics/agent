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
#[path = "."]
mod tests {
    // standard crates
    use std::collections::BTreeSet;

    // internal crates
    use crate::disk::{self, Layout};
    use crate::models::{Deployment, DplActivity, FileRule, FileRuleSource, Release};
    use crate::test_utils::filesys::dirs as test_dirs;

    // =============================== TEST HELPERS ================================= //
    fn rule_with(id: &str, glob: &str, window_secs: i64) -> FileRule {
        FileRule {
            id: id.to_string(),
            source: FileRuleSource {
                glob: glob.to_string(),
                stability_window_secs: window_secs,
            },
            ..Default::default()
        }
    }

    fn ids(rules: &[FileRule]) -> BTreeSet<String> {
        rules.iter().map(|rule| rule.id.clone()).collect()
    }

    struct Stores {
        _dir: test_dirs::TempDir,
        deployments: disk::Deployments,
        releases: disk::Releases,
        file_rules: disk::FileRules,
    }

    impl Stores {
        async fn new() -> Self {
            let dir = test_dirs::temp("testing").unwrap();
            let layout = Layout::new(dir.to_dir());
            let deployments = disk::Deployments::spawn(64, layout.deployments(), 1000)
                .await
                .unwrap()
                .handle;
            let releases = disk::Releases::spawn(64, layout.releases(), 1000)
                .await
                .unwrap()
                .handle;
            let file_rules = disk::FileRules::spawn(64, layout.file_rules(), 1000)
                .await
                .unwrap()
                .handle;
            Self {
                _dir: dir,
                deployments,
                releases,
                file_rules,
            }
        }

        async fn seed_deployed(&self, dpl_id: &str, release_id: &str, rules: &[FileRule]) {
            let rule_ids = rules.iter().map(|rule| rule.id.clone()).collect::<Vec<_>>();
            self.seed_deployment(dpl_id, DplActivity::Deployed, release_id)
                .await;
            self.seed_release(release_id, &rule_ids).await;
            for rule in rules {
                self.put_rule(rule.clone()).await;
            }
        }

        async fn seed_deployment(
            &self,
            dpl_id: &str,
            activity_status: DplActivity,
            release_id: &str,
        ) {
            self.deployments
                .write_if_absent(
                    dpl_id.to_string(),
                    Deployment {
                        id: dpl_id.to_string(),
                        activity_status,
                        release_id: release_id.to_string(),
                        ..Default::default()
                    },
                    |_, _| false,
                )
                .await
                .unwrap();
        }

        async fn seed_release(&self, release_id: &str, rule_ids: &[String]) {
            self.releases
                .write_if_absent(
                    release_id.to_string(),
                    Release {
                        id: release_id.to_string(),
                        file_rule_ids: rule_ids.to_vec(),
                        ..Default::default()
                    },
                    |_, _| false,
                )
                .await
                .unwrap();
        }

        async fn put_rule(&self, rule: FileRule) {
            self.file_rules
                .write_if_absent(rule.id.clone(), rule, |_, _| false)
                .await
                .unwrap();
        }

        async fn find_deployed(&self) -> Result<Option<Deployment>, disk::DiskErr> {
            crate::disk::deployments::find_deployed(&self.deployments).await
        }

        async fn file_rules_for_deployment(
            &self,
            deployment: &Deployment,
        ) -> Result<Vec<FileRule>, disk::DiskErr> {
            super::file_rules_for_deployment(&self.releases, &self.file_rules, deployment).await
        }

        async fn file_rules_for_deployed(
            &self,
        ) -> Result<Option<disk::DeployedFileRules>, disk::DiskErr> {
            super::file_rules_for_deployed(&self.deployments, &self.releases, &self.file_rules)
                .await
        }
    }

    #[path = "file_rules_deployment_tests.rs"]
    mod file_rules_for_deployment;

    mod file_rules_for_deployed {
        use super::*;

        // file_rules_for_deployed composes find_deployed + file_rules_for_deployment:
        // a Deployed deployment resolves to the deployment and its rules.
        #[tokio::test]
        async fn deployed_resolves_to_rules() {
            let stores = Stores::new().await;
            let rule1 = rule_with("r1", "/none/*.mcap", 0);
            let rule2 = rule_with("r2", "/none/*.mcap", 0);
            stores.seed_deployed("dpl", "rel", &[rule1, rule2]).await;

            let deployed = stores
                .file_rules_for_deployed()
                .await
                .unwrap()
                .expect("expected a deployed deployment");
            assert_eq!(deployed.deployment.id, "dpl");
            assert_eq!(
                ids(&deployed.rules),
                BTreeSet::from(["r1".to_string(), "r2".to_string()])
            );
        }

        // With only a Queued deployment, file_rules_for_deployed returns None.
        #[tokio::test]
        async fn none_when_not_deployed() {
            let stores = Stores::new().await;
            stores
                .seed_deployment("dpl", DplActivity::Queued, "rel")
                .await;

            let resolved = stores.file_rules_for_deployed().await.unwrap();
            assert!(resolved.is_none());
        }

        // A Deployed deployment whose release references [r1,r2] but only r1's body is
        // present surfaces the missing body as DiskErr::CacheErr through the composed fn.
        #[tokio::test]
        async fn missing_body_errors() {
            let stores = Stores::new().await;
            let rule1 = rule_with("r1", "/none/*.mcap", 0);
            let rule2 = rule_with("r2", "/none/*.mcap", 0);
            stores
                .seed_deployment("dpl", DplActivity::Deployed, "rel")
                .await;
            stores
                .seed_release("rel", &[rule1.id.clone(), rule2.id.clone()])
                .await;
            stores.put_rule(rule1).await;

            let err = stores.file_rules_for_deployed().await.unwrap_err();
            assert!(matches!(err, crate::disk::DiskErr::CacheErr(_)));
        }
    }
}
