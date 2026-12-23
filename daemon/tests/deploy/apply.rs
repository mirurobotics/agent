// internal crates
use crate::test_utils::filesys::{access::make_read_only, dirs as test_dirs};
use miru_daemon::deploy::apply::{self, apply, Outcome};
use miru_daemon::deploy::fsm::RetryPolicy;
use miru_daemon::deploy::DeployErr;
use miru_daemon::disk;
use miru_daemon::filesys::dirs;
use miru_daemon::filesys::{files, File, Overwrite, PathExt};
use miru_daemon::models::{
    ConfigInstance, Deployment, DplActivity, DplErrStatus, DplTarget, FileRule, FileRuleSource,
    Release,
};

// external crates
use chrono::TimeDelta;

// ================================= FIXTURE ===================================== //
struct Fixture {
    deployments: disk::Deployments,
    cfg_insts: disk::CfgInsts,
    cfg_inst_content: disk::CfgInstContent,
    releases: disk::Releases,
    file_rules: disk::FileRules,
    temp_dir: test_dirs::TempDir,
}

impl Fixture {
    async fn new() -> Self {
        let temp_dir = test_dirs::temp("apply-test").unwrap();
        let resources_dir = temp_dir.subdir("resources");

        let (deployments, _) =
            disk::Deployments::spawn(16, resources_dir.file("deployments.json"), 1000)
                .await
                .unwrap();
        let (cfg_insts, _) = disk::CfgInsts::spawn(16, resources_dir.file("ci_index.json"), 1000)
            .await
            .unwrap();
        let (cfg_inst_content, _) =
            disk::CfgInstContent::spawn(16, resources_dir.subdir("content"), 1000)
                .await
                .unwrap();
        let (releases, _) = disk::Releases::spawn(16, resources_dir.file("releases.json"), 1000)
            .await
            .unwrap();
        let (file_rules, _) =
            disk::FileRules::spawn(16, resources_dir.file("file_rules.json"), 1000)
                .await
                .unwrap();

        Self {
            deployments,
            cfg_insts,
            cfg_inst_content,
            releases,
            file_rules,
            temp_dir,
        }
    }

    fn fixture_path(&self, rel: &str) -> String {
        self.temp_dir.path().join(rel).display().to_string()
    }

    async fn seed_cfg_inst(&self, cfg_inst: &ConfigInstance, content: String) {
        self.cfg_insts
            .write(
                cfg_inst.id.clone(),
                cfg_inst.clone(),
                |_, _| false,
                Overwrite::Allow,
            )
            .await
            .unwrap();
        self.cfg_inst_content
            .write(cfg_inst.id.clone(), content, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();
    }

    async fn seed_cfg_inst_index_only(&self, cfg_inst: &ConfigInstance) {
        self.cfg_insts
            .write(
                cfg_inst.id.clone(),
                cfg_inst.clone(),
                |_, _| false,
                Overwrite::Allow,
            )
            .await
            .unwrap();
    }

    async fn seed_cfg_inst_content(&self, cfg_inst: &ConfigInstance, content: String) {
        self.cfg_inst_content
            .write(cfg_inst.id.clone(), content, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();
    }

    async fn seed_for_removal(&self, id: &str, cfg_insts: &[&ConfigInstance]) {
        let ids = cfg_insts
            .iter()
            .map(|cfg_inst| cfg_inst.id.clone())
            .collect();
        let dpl = make_deployment(id, DplTarget::Archived, DplActivity::Deployed, ids);
        self.seed_deployment(&dpl).await;
    }

    async fn seed_release(&self, release_id: &str, rules: &[FileRule]) {
        let release = Release {
            id: release_id.to_string(),
            file_rule_ids: rules.iter().map(|rule| rule.id.clone()).collect(),
            ..Default::default()
        };
        self.releases
            .write(release.id.clone(), release, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();
        for rule in rules {
            self.file_rules
                .write(
                    rule.id.clone(),
                    rule.clone(),
                    |_, _| false,
                    Overwrite::Allow,
                )
                .await
                .unwrap();
        }
    }

    async fn deploy(&self, id: &str, cfg_insts: &[&ConfigInstance]) {
        self.seed_for_deploy(id, cfg_insts).await;
        self.apply().await.unwrap();
    }

    async fn apply_with_retry_policy(
        &self,
        retry_policy: RetryPolicy,
    ) -> Result<Vec<Outcome>, DeployErr> {
        let storage = self.storage();
        let opts = apply::DeployOpts { retry_policy };
        let args = apply::Args {
            storage: &storage,
            opts: &opts,
        };
        apply(&args).await
    }

    async fn apply(&self) -> Result<Vec<Outcome>, DeployErr> {
        let storage = self.storage();
        let opts = apply::DeployOpts {
            retry_policy: RetryPolicy::default(),
        };
        let args = apply::Args {
            storage: &storage,
            opts: &opts,
        };
        apply(&args).await
    }

    async fn seed_for_deploy(&self, id: &str, cfg_insts: &[&ConfigInstance]) {
        let ids = cfg_insts
            .iter()
            .map(|cfg_inst| cfg_inst.id.clone())
            .collect();
        let dpl = make_deployment(id, DplTarget::Deployed, DplActivity::Queued, ids);
        self.seed_deployment(&dpl).await;
    }

    async fn seed_deployment(&self, deployment: &Deployment) {
        let release = Release {
            id: deployment.release_id.clone(),
            ..Default::default()
        };
        self.releases
            .write_if_absent(release.id.clone(), release, |_, _| false)
            .await
            .unwrap();
        self.deployments
            .write(
                deployment.id.clone(),
                deployment.clone(),
                |_, _| false,
                Overwrite::Allow,
            )
            .await
            .unwrap();
    }

    fn storage(&self) -> apply::Storage<'_> {
        apply::Storage {
            deployments: &self.deployments,
            cfg_insts: disk::CfgInstRef {
                index: &self.cfg_insts,
                content: &self.cfg_inst_content,
            },
            releases: &self.releases,
            file_rules: &self.file_rules,
        }
    }
}

// ================================= HELPERS ===================================== //
fn make_cfg_inst(filepath: String) -> ConfigInstance {
    ConfigInstance {
        filepath,
        ..Default::default()
    }
}

fn make_deployment(
    id: &str,
    target: DplTarget,
    activity: DplActivity,
    cfg_inst_ids: Vec<String>,
) -> Deployment {
    Deployment {
        id: id.to_string(),
        target_status: target,
        activity_status: activity,
        config_instance_ids: cfg_inst_ids,
        ..Default::default()
    }
}

// `Outcome` can't derive `PartialEq`, since `DeployErr` has non-comparable variants.
#[derive(Debug, PartialEq, Eq)]
struct ComparableOutcome {
    id: String,
    activity: DplActivity,
    error_status: DplErrStatus,
    attempts: u32,
    has_error: bool,
    has_wait: bool,
    in_cooldown: bool,
    transitioned: bool,
}

impl From<&Outcome> for ComparableOutcome {
    fn from(outcome: &Outcome) -> Self {
        Self {
            id: outcome.deployment.id.clone(),
            activity: outcome.deployment.activity_status,
            error_status: outcome.deployment.error_status,
            attempts: outcome.deployment.attempts,
            has_error: outcome.error.is_some(),
            has_wait: outcome.wait.is_some(),
            in_cooldown: outcome.deployment.is_in_cooldown(),
            transitioned: outcome.transitioned,
        }
    }
}

#[path = "apply_deploy.rs"]
mod deploy;

#[path = "apply_deploy_errors.rs"]
mod deploy_errors;

#[path = "apply_deploy_failure_effects.rs"]
mod deploy_failure_effects;

#[path = "apply_remove.rs"]
mod remove;

#[path = "apply_remove_errors.rs"]
mod remove_errors;

#[path = "apply_actions.rs"]
mod actions;

#[path = "apply_ordering_and_composition.rs"]
mod ordering_and_composition;
