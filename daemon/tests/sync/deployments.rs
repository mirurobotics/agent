// standard crates
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

// internal crates
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::deploy::{apply, fsm};
use miru_daemon::disk::{
    self, CfgInstContent, CfgInsts, Deployments, FileRules, GitCommits, Releases,
};
use miru_daemon::events::hub::{EventHub, SpawnOptions};
use miru_daemon::filesys::{Overwrite, PathExt};
use miru_daemon::models::{self, DplActivity, DplErrStatus, DplTarget};
use miru_daemon::sync::deployments::{sync, SyncArgs};
use miru_daemon::sync::SyncErr;

// test crates
use crate::mocks::http_client::{app_err, network_err, Call, CapturedRequest, MockClient};
use crate::sync::sync_fixtures::*;
use backend_api::models::{
    Deployment as BackendDeployment, DeploymentActivityStatus as BackendActivityStatus,
    DeploymentErrorStatus as BackendErrorStatus, DeploymentTargetStatus as BackendTargetStatus,
    UpdateDeploymentRequest,
};

// external crates
use chrono::{DateTime, TimeDelta, Utc};

// ========================= FIXTURE ========================= //
struct Fixture {
    deployment_stor: Deployments,
    cfg_inst_stor: CfgInsts,
    cfg_inst_content_stor: CfgInstContent,
    release_stor: Releases,
    git_commit_stor: GitCommits,
    file_rule_stor: FileRules,
    http_client: MockClient,
    retry_policy: fsm::RetryPolicy,
    event_hub: EventHub,
    dir: test_dirs::TempDir,
}

impl Fixture {
    async fn new(name: &str) -> Self {
        let dir = test_dirs::temp(name).unwrap();
        let (deployment_stor, _) = Deployments::spawn(16, dir.file("deployments.json"), 1000)
            .await
            .unwrap();
        let (cfg_inst_stor, _) = CfgInsts::spawn(16, dir.file("cfg_insts.json"), 1000)
            .await
            .unwrap();
        let (content_stor, _) = CfgInstContent::spawn(16, dir.subdir("cfg_inst_content"), 1000)
            .await
            .unwrap();
        let (release_stor, _) = Releases::spawn(16, dir.file("releases.json"), 1000)
            .await
            .unwrap();
        let (git_commit_stor, _) = GitCommits::spawn(16, dir.file("git_commits.json"), 1000)
            .await
            .unwrap();
        let (file_rule_stor, _) = FileRules::spawn(16, dir.file("file_rules.json"), 1000)
            .await
            .unwrap();
        let log_file = dir.file("events.jsonl");
        let (event_hub, _hub_handle) = EventHub::spawn(log_file, SpawnOptions::default())
            .await
            .unwrap();
        Self {
            deployment_stor,
            cfg_inst_stor,
            cfg_inst_content_stor: content_stor,
            release_stor,
            git_commit_stor,
            file_rule_stor,
            http_client: MockClient::default(),
            retry_policy: fsm::RetryPolicy::default(),
            event_hub,
            dir,
        }
    }

    async fn sync(&self) -> Result<Option<TimeDelta>, SyncErr> {
        let opts = apply::DeployOpts {
            retry_policy: self.retry_policy,
        };
        sync(&SyncArgs {
            storage: &miru_daemon::sync::deployments::Storage {
                deployments: &self.deployment_stor,
                cfg_insts: disk::CfgInstRef {
                    index: &self.cfg_inst_stor,
                    content: &self.cfg_inst_content_stor,
                },
                releases: &self.release_stor,
                git_commits: &self.git_commit_stor,
                file_rules: &self.file_rule_stor,
            },
            http_client: &self.http_client,
            opts: &opts,
            token: "test_token",
            event_hub: &self.event_hub,
        })
        .await
    }

    async fn seed_deployment(&self, dpl: models::Deployment) {
        self.deployment_stor
            .write(dpl.id.clone(), dpl, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();
    }

    async fn seed_cfg_inst_content(&self, id: &str) {
        self.cfg_inst_content_stor
            .write(
                id.to_string(),
                "{}".to_string(),
                |_, _| false,
                Overwrite::Allow,
            )
            .await
            .unwrap();
    }

    async fn dirty_ids(&self) -> Vec<String> {
        let dirty = self.deployment_stor.get_dirty_entries().await.unwrap();
        dirty.into_iter().map(|entry| entry.value.id).collect()
    }

    fn fixture_path(&self, rel: &str) -> String {
        self.dir.path().join(rel).display().to_string()
    }
}

fn push_bodies(requests: &[CapturedRequest]) -> Vec<UpdateDeploymentRequest> {
    requests
        .iter()
        .filter(|request| request.call == Call::UpdateDeployment)
        .map(|request| {
            serde_json::from_str(request.body.as_deref().expect("push should have a body"))
                .expect("push body should deserialize as UpdateDeploymentRequest")
        })
        .collect()
}

fn cfg_inst_args(fixture: &Fixture, ids: &[&str]) -> Vec<CfgInstArgs> {
    ids.iter()
        .map(|id| CfgInstArgs {
            id: (*id).to_string(),
            filepath: fixture.fixture_path(&format!("{id}.json")),
        })
        .collect()
}

// ========================= TESTS ========================= //
#[tokio::test]
async fn empty_sync_returns_none() {
    let fixture = Fixture::new("sync_empty_none").await;
    assert_eq!(fixture.sync().await.unwrap(), None);
}

mod pull_success {
    use super::*;

    #[tokio::test]
    async fn stores_deployment_and_config_instances() {
        let fixture = Fixture::new("stores_deployment_and_config_instances").await;
        let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1", "cfg_inst_2"]);
        let backend_dep = make_deployment("dpl_1", cfg_inst_args);
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        fixture.sync().await.unwrap();

        assert_deployment_stored(&fixture.deployment_stor, "dpl_1").await;
        assert_cfg_inst_stored(&fixture.cfg_inst_stor, "cfg_inst_1").await;
        assert_cfg_inst_stored(&fixture.cfg_inst_stor, "cfg_inst_2").await;
    }

    #[tokio::test]
    async fn stores_multiple_deployments() {
        let fixture = Fixture::new("stores_multiple_deployments").await;
        let cfg_inst_args_1 = cfg_inst_args(&fixture, &["cfg_inst_a", "cfg_inst_c"]);
        let dpl_1 = make_deployment("dpl_1", cfg_inst_args_1);
        let cfg_inst_args_2 = cfg_inst_args(&fixture, &["cfg_inst_b", "cfg_inst_d"]);
        let dpl_2 = make_archived_dpl("dpl_2", cfg_inst_args_2);
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![dpl_1.clone(), dpl_2.clone()]));
        fixture.sync().await.unwrap();

        assert_deployment_stored(&fixture.deployment_stor, "dpl_1").await;
        assert_deployment_stored(&fixture.deployment_stor, "dpl_2").await;

        assert_cfg_inst_stored(&fixture.cfg_inst_stor, "cfg_inst_a").await;
        assert_cfg_inst_stored(&fixture.cfg_inst_stor, "cfg_inst_b").await;
        assert_cfg_inst_stored(&fixture.cfg_inst_stor, "cfg_inst_c").await;
        assert_cfg_inst_stored(&fixture.cfg_inst_stor, "cfg_inst_d").await;
    }

    #[tokio::test]
    async fn stores_release_and_git_commit_from_expansion() {
        let fixture = Fixture::new("sync_release_gc").await;
        let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1"]);
        let dpl = make_deployment_with_release("dpl_1", cfg_inst_args, "rel_1", Some("gc_1"));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![dpl.clone()]));

        fixture.sync().await.unwrap();

        assert_deployment_stored(&fixture.deployment_stor, "dpl_1").await;
        assert_release_stored(&fixture.release_stor, "rel_1").await;
        assert_git_commit_stored(&fixture.git_commit_stor, "gc_1").await;
    }

    #[tokio::test]
    async fn stores_file_rules_from_expanded_release() {
        let fixture = Fixture::new("sync_file_rules").await;
        let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1"]);
        let dpl = make_dpl_with_file_rules("dpl_1", cfg_inst_args, &["upl_rule_1", "upl_rule_2"]);
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![dpl.clone()]));

        fixture.sync().await.unwrap();

        assert_deployment_stored(&fixture.deployment_stor, "dpl_1").await;
        assert_file_rule_stored(&fixture.file_rule_stor, "upl_rule_1").await;
        assert_file_rule_stored(&fixture.file_rule_stor, "upl_rule_2").await;
    }

    #[tokio::test]
    async fn populates_release_file_rule_ids() {
        let fixture = Fixture::new("sync_release_file_rule_ids").await;
        let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1"]);
        let dpl = make_dpl_with_file_rules("dpl_1", cfg_inst_args, &["upl_rule_1", "upl_rule_2"]);
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![dpl.clone()]));

        fixture.sync().await.unwrap();

        let release = read_release(&fixture.release_stor, "dpl_1_rel").await;
        assert_eq!(
            release.file_rule_ids,
            vec!["upl_rule_1".to_string(), "upl_rule_2".to_string()]
        );
    }

    #[tokio::test]
    async fn stores_release_without_git_commit() {
        let fixture = Fixture::new("sync_release_no_gc").await;
        let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1"]);
        let dpl = make_deployment_with_release("dpl_1", cfg_inst_args, "rel_2", None);
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![dpl.clone()]));

        fixture.sync().await.unwrap();

        assert_deployment_stored(&fixture.deployment_stor, "dpl_1").await;
        assert_release_stored(&fixture.release_stor, "rel_2").await;

        let git_commits = fixture.git_commit_stor.values().await.unwrap();
        assert!(git_commits.is_empty(), "no git commit should be stored");
    }

    #[tokio::test]
    async fn merge_preserves_agent_fields() {
        let fixture = Fixture::new("sync_merge").await;

        let future_cooldown = Utc::now() + chrono::TimeDelta::seconds(3600);
        let seeded = models::Deployment {
            id: "dpl_1".to_string(),
            activity_status: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            target_status: DplTarget::Deployed,
            created_at: DateTime::<Utc>::UNIX_EPOCH,
            config_instance_ids: vec!["cfg_inst_1".to_string()],
            attempts: 5,
            cooldown_ends_at: future_cooldown,
            ..Default::default()
        };
        fixture.seed_deployment(seeded.clone()).await;

        let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1", "cfg_inst_2"]);
        let backend_dep = make_deployment("dpl_1", cfg_inst_args);
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        fixture.sync().await.unwrap();

        let cached = read_deployment(&fixture.deployment_stor, "dpl_1").await;
        assert_eq!(seeded, cached);
    }

    #[tokio::test]
    async fn pull_preserves_existing_dirty_flag_for_push() {
        let fixture = Fixture::new("pull_preserves_dirty_flag").await;

        let seeded = models::Deployment {
            id: "dpl_1".to_string(),
            activity_status: DplActivity::Staged,
            error_status: DplErrStatus::None,
            target_status: DplTarget::Staged,
            config_instance_ids: vec!["cfg_inst_1".to_string()],
            ..Default::default()
        };
        fixture
            .deployment_stor
            .write("dpl_1".to_string(), seeded, |_, _| true, Overwrite::Allow)
            .await
            .unwrap();

        let backend_dep = BackendDeployment {
            activity_status: BackendActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_STAGED,
            target_status: BackendTargetStatus::DEPLOYMENT_TARGET_STATUS_STAGED,
            ..make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]))
        };
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        fixture.sync().await.unwrap();

        assert_eq!(
            fixture.http_client.call_count(Call::UpdateDeployment),
            1,
            "a Staged/Staged deployment is pushed only if the pull keeps its dirty flag"
        );
    }
}

#[path = "deployments_pull_content.rs"]
mod pull_content;

#[path = "deployments_pull_retries.rs"]
mod pull_retries;

mod pull_failure {
    use super::*;

    #[tokio::test]
    async fn cfg_inst_not_expanded_error() {
        let fixture = Fixture::new("cfg_insts_not_expanded_error").await;
        let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1", "cfg_inst_2"]);
        let unexpanded = BackendDeployment {
            config_instances: None,
            ..make_deployment("dpl_1", cfg_inst_args)
        };
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![unexpanded.clone()]));

        let err = fixture.sync().await.unwrap_err();
        let is_unexpanded = matches!(err, SyncErr::CfgInstsNotExpanded(_))
            || matches!(
                &err,
                SyncErr::SyncErrors(sync_errs) if sync_errs.errors.iter().any(|err| matches!(err, SyncErr::CfgInstsNotExpanded(_)))
            );
        assert!(
            is_unexpanded,
            "expected CfgInstsNotExpanded (or SyncErrors containing it), got: {err:?}"
        );
    }

    #[tokio::test]
    async fn file_rules_not_expanded_error() {
        let fixture = Fixture::new("file_rules_not_expanded_error").await;
        let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1"]);
        let mut unexpanded = make_deployment_with_release("dpl_1", cfg_inst_args, "rel_1", None);
        unexpanded.release.as_mut().unwrap().file_rules = None;
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![unexpanded.clone()]));

        let err = fixture.sync().await.unwrap_err();
        let is_unexpanded = matches!(err, SyncErr::FileRulesNotExpanded(_))
            || matches!(
                &err,
                SyncErr::SyncErrors(sync_errs) if sync_errs.errors.iter().any(|err| matches!(err, SyncErr::FileRulesNotExpanded(_)))
            );
        assert!(
            is_unexpanded,
            "expected FileRulesNotExpanded (or SyncErrors containing it), got: {err:?}"
        );
    }

    #[tokio::test]
    async fn list_failure_still_pulls_cached_deployment_content() {
        let fixture = Fixture::new("sync_list_fail_cached").await;

        let seeded = models::Deployment {
            id: "dpl_1".to_string(),
            activity_status: DplActivity::Queued,
            error_status: DplErrStatus::None,
            target_status: DplTarget::Deployed,
            config_instance_ids: vec!["cfg_inst_1".to_string()],
            ..Default::default()
        };
        fixture.seed_deployment(seeded).await;

        let cfg_inst_index_entry = models::ConfigInstance {
            id: "cfg_inst_1".to_string(),
            ..Default::default()
        };
        fixture
            .cfg_inst_stor
            .write(
                "cfg_inst_1".to_string(),
                cfg_inst_index_entry,
                |_, _| false,
                Overwrite::Allow,
            )
            .await
            .unwrap();

        fixture
            .http_client
            .set_list_all_deployments(|| Err(app_err()));
        fixture
            .http_client
            .set_get_cfg_inst_content(|_id| Ok("fetched content".to_string()));

        fixture.sync().await.unwrap_err();

        let content = read_content(&fixture.cfg_inst_content_stor, "cfg_inst_1").await;
        assert_eq!(content, "fetched content");
        assert_eq!(
            fixture
                .http_client
                .call_count(Call::GetConfigInstanceContent),
            1
        );
    }
}

#[path = "deployments_pull_content_failure.rs"]
mod pull_content_failure;

#[path = "deployments_apply_success.rs"]
pub mod apply_success;

#[path = "deployments_apply_failure.rs"]
pub mod apply_failure;

#[path = "deployments_apply_error_isolation.rs"]
mod apply_error_isolation;

#[path = "deployments_push_success.rs"]
mod push_success;

#[path = "deployments_push_failure.rs"]
mod push_failure;

#[path = "deployments_cross_phase.rs"]
mod cross_phase;

#[path = "deployments_idempotency.rs"]
mod idempotency;

#[path = "deployments_event_emission.rs"]
mod event_emission;
