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
    async fn fetches_content_individually() {
        let fixture = Fixture::new("sync_content_individual").await;
        let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1", "cfg_inst_2"]);
        let backend_dep = make_deployment("dpl_1", cfg_inst_args);
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
        fixture.http_client.set_get_cfg_inst_content(|id| match id {
            "cfg_inst_1" => Ok(r#"{"alpha": true}"#.to_string()),
            "cfg_inst_2" => Ok("beta: yes".to_string()),
            other => panic!("unexpected config instance id: {other}"),
        });

        fixture.sync().await.unwrap();

        let content_1 = read_content(&fixture.cfg_inst_content_stor, "cfg_inst_1").await;
        assert_eq!(content_1, r#"{"alpha": true}"#);

        let content_2 = read_content(&fixture.cfg_inst_content_stor, "cfg_inst_2").await;
        assert_eq!(content_2, "beta: yes");

        assert_eq!(
            fixture
                .http_client
                .call_count(Call::GetConfigInstanceContent),
            2
        );
    }

    #[tokio::test]
    async fn content_already_cached_skips_fetch() {
        let fixture = Fixture::new("sync_content_cached").await;
        let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1"]);
        let backend_dep = make_deployment("dpl_1", cfg_inst_args);
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        fixture
            .cfg_inst_content_stor
            .write(
                "cfg_inst_1".to_string(),
                "old content".to_string(),
                |_, _| false,
                Overwrite::Allow,
            )
            .await
            .unwrap();
        fixture.sync().await.unwrap();

        assert_eq!(
            fixture
                .http_client
                .call_count(Call::GetConfigInstanceContent),
            0,
            "should skip HTTP fetch when content is already cached"
        );

        let content = read_content(&fixture.cfg_inst_content_stor, "cfg_inst_1").await;
        assert_eq!(content, "old content");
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

    #[tokio::test]
    async fn shared_config_instance_across_deployments() {
        let fixture = Fixture::new("sync_shared_cfg_inst").await;

        let cfg_inst_args = cfg_inst_args(&fixture, &["shared_cfg_inst"]);
        let dpl_1 = make_deployment("dpl_1", cfg_inst_args.clone());
        let dpl_2 = make_archived_dpl("dpl_2", cfg_inst_args);
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![dpl_1.clone(), dpl_2.clone()]));
        fixture
            .http_client
            .set_get_cfg_inst_content(|_id| Ok("shared content".to_string()));
        fixture.sync().await.unwrap();

        assert_eq!(
            fixture
                .http_client
                .call_count(Call::GetConfigInstanceContent),
            1,
            "shared config instance content should be fetched only once"
        );

        let content = read_content(&fixture.cfg_inst_content_stor, "shared_cfg_inst").await;
        assert_eq!(content, "shared content");
    }

    #[tokio::test(start_paused = true)]
    async fn pull_deployments_retries_on_network_error() {
        let fixture = Fixture::new("sync_retry_pull").await;
        let call_count = AtomicUsize::new(0);
        let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1"]);
        let backend_dep = make_deployment("dpl_1", cfg_inst_args);
        fixture.http_client.set_list_all_deployments(move || {
            let call_index = call_count.fetch_add(1, Ordering::SeqCst);
            if call_index < 2 {
                Err(network_err())
            } else {
                Ok(vec![backend_dep.clone()])
            }
        });

        fixture.sync().await.unwrap();

        assert_eq!(fixture.http_client.call_count(Call::ListDeployments), 3);

        assert_deployment_stored(&fixture.deployment_stor, "dpl_1").await;
    }

    #[tokio::test]
    async fn pull_deployments_no_retry_on_app_error() {
        let fixture = Fixture::new("sync_retry_no_app").await;
        fixture
            .http_client
            .set_list_all_deployments(|| Err(app_err()));

        fixture.sync().await.unwrap_err();
        assert_eq!(fixture.http_client.call_count(Call::ListDeployments), 1);

        assert_deployment_not_stored(&fixture.deployment_stor, "dpl_1").await;
    }

    #[tokio::test(start_paused = true)]
    async fn pull_deployments_exhausts_retries() {
        let fixture = Fixture::new("sync_retry_exhaust").await;
        fixture
            .http_client
            .set_list_all_deployments(|| Err(network_err()));

        let result = fixture.sync().await;
        assert!(result.is_err());

        assert_eq!(
            fixture.http_client.call_count(Call::ListDeployments),
            3,
            "should make 3 total attempts before giving up"
        );
    }
}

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
    async fn content_partial_failure_fetches_remaining() {
        let fixture = Fixture::new("sync_content_partial").await;
        let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1", "cfg_inst_2"]);
        let backend_dep = make_deployment("dpl_1", cfg_inst_args);
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
        fixture.http_client.set_get_cfg_inst_content(|id| match id {
            "cfg_inst_1" => Err(app_err()),
            "cfg_inst_2" => Ok("success content".to_string()),
            other => panic!("unexpected config instance id: {other}"),
        });

        let err = fixture.sync().await.unwrap_err();

        assert_content_not_stored(&fixture.cfg_inst_content_stor, "cfg_inst_1").await;
        let content_2 = read_content(&fixture.cfg_inst_content_stor, "cfg_inst_2").await;
        assert_eq!(content_2, "success content");

        assert_eq!(
            fixture
                .http_client
                .call_count(Call::GetConfigInstanceContent),
            2,
            "both content fetches should be attempted"
        );

        assert_num_content_errs(err, 1);
    }

    #[tokio::test]
    async fn content_all_fetches_fail() {
        let fixture = Fixture::new("sync_content_all_fail").await;
        let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1", "cfg_inst_2"]);
        let backend_dep = make_deployment("dpl_1", cfg_inst_args);
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
        fixture
            .http_client
            .set_get_cfg_inst_content(|_id| Err(app_err()));

        let err = fixture.sync().await.unwrap_err();

        assert_content_not_stored(&fixture.cfg_inst_content_stor, "cfg_inst_1").await;
        assert_content_not_stored(&fixture.cfg_inst_content_stor, "cfg_inst_2").await;

        assert_eq!(
            fixture
                .http_client
                .call_count(Call::GetConfigInstanceContent),
            2,
            "both content fetches should be attempted"
        );

        assert_num_content_errs(err, 2);
    }

    fn assert_num_content_errs(err: SyncErr, expected: usize) {
        match err {
            SyncErr::SyncErrors(sync_errs) => {
                let content_err = sync_errs
                    .errors
                    .iter()
                    .find(|err| matches!(err, SyncErr::SyncErrors(_)));
                assert!(content_err.is_some(), "should contain content pull error");
                if let Some(SyncErr::SyncErrors(inner)) = content_err {
                    assert_eq!(inner.errors.len(), expected, "content fetch errors");
                }
            }
            other => panic!("expected SyncErrors, got: {other:?}"),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn content_fetches_run_concurrently() {
        let fixture = Fixture::new("sync_content_concurrent").await;
        let ids = ["cfg_inst_1", "cfg_inst_2", "cfg_inst_3", "cfg_inst_4"];
        let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &ids));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
        fixture
            .http_client
            .set_get_cfg_inst_content(|_id| Err(network_err()));

        let start = tokio::time::Instant::now();
        fixture.sync().await.unwrap_err();

        let elapsed = start.elapsed();
        assert!(
            elapsed < Duration::from_secs(3),
            "content fetches should overlap: one at a time takes at least 4s, took {elapsed:?}"
        );
        assert_eq!(
            fixture
                .http_client
                .call_count(Call::GetConfigInstanceContent),
            12,
            "each fetch should make 3 attempts"
        );
    }

    #[tokio::test]
    async fn failure_still_applies_and_pushes() {
        let fixture = Fixture::new("sync_pull_fail_push").await;
        let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1", "cfg_inst_2"]);
        let backend_dep = make_deployment("dpl_1", cfg_inst_args);
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
        fixture
            .http_client
            .set_get_cfg_inst_content(|_id| Err(app_err()));

        let err = fixture.sync().await.unwrap_err();
        assert!(
            matches!(err, SyncErr::SyncErrors(_)),
            "error should be SyncErrors"
        );
        assert!(
            fixture.http_client.call_count(Call::UpdateDeployment) > 0,
            "push should still execute despite pull content failure"
        );
    }

    #[tokio::test]
    async fn multiple_deployments_partial_content_failure() {
        let fixture = Fixture::new("sync_multi_dpl_partial").await;
        let cfg_inst_args_1 = cfg_inst_args(&fixture, &["cfg_inst_a"]);
        let cfg_inst_args_2 = cfg_inst_args(&fixture, &["cfg_inst_b"]);
        let dpl_1 = make_archived_dpl("dpl_1", cfg_inst_args_1);
        let dpl_2 = make_deployment("dpl_2", cfg_inst_args_2);
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![dpl_1.clone(), dpl_2.clone()]));
        fixture.http_client.set_get_cfg_inst_content(|id| match id {
            "cfg_inst_a" => Err(app_err()),
            "cfg_inst_b" => Ok("b content".to_string()),
            other => panic!("unexpected config instance id: {other}"),
        });

        fixture.sync().await.unwrap_err();

        let content_b = read_content(&fixture.cfg_inst_content_stor, "cfg_inst_b").await;
        assert_eq!(content_b, "b content");

        assert_content_not_stored(&fixture.cfg_inst_content_stor, "cfg_inst_a").await;
    }

    #[tokio::test]
    async fn index_without_content_recovers_on_next_sync() {
        let fixture = Fixture::new("sync_content_recovery").await;
        let cfg_inst_args = cfg_inst_args(&fixture, &["cfg_inst_1"]);
        let backend_dep = make_deployment("dpl_1", cfg_inst_args);

        let call_count = std::sync::atomic::AtomicUsize::new(0);
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
        fixture.http_client.set_get_cfg_inst_content(move |_id| {
            let call_index = call_count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if call_index == 0 {
                Err(app_err())
            } else {
                Ok("recovered content".to_string())
            }
        });

        fixture.sync().await.unwrap_err();
        assert_content_not_stored(&fixture.cfg_inst_content_stor, "cfg_inst_1").await;

        fixture.sync().await.unwrap();
        let content = read_content(&fixture.cfg_inst_content_stor, "cfg_inst_1").await;
        assert_eq!(content, "recovered content");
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

pub mod apply_success {
    use super::*;

    #[tokio::test]
    async fn deploy_queued_deployment() {
        let fixture = Fixture::new("apply_deploy_queued").await;
        let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        fixture.sync().await.unwrap();

        let cached = read_deployment(&fixture.deployment_stor, "dpl_1").await;
        assert_eq!(cached.activity_status, DplActivity::Deployed);
        assert_eq!(cached.error_status, DplErrStatus::None);
    }

    #[tokio::test]
    async fn archive_queued_deployment() {
        let fixture = Fixture::new("apply_archive_queued").await;
        let backend_dep = make_archived_dpl("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        fixture.sync().await.unwrap();

        let cached = read_deployment(&fixture.deployment_stor, "dpl_1").await;
        assert_eq!(cached.activity_status, DplActivity::Archived);
        assert_eq!(cached.error_status, DplErrStatus::None);
    }

    #[tokio::test]
    async fn sync_returns_wait_for_deployment_in_cooldown() {
        let fixture = Fixture::new("sync_wait_cooldown").await;

        let future_cooldown = Utc::now() + TimeDelta::seconds(30);
        let seeded = models::Deployment {
            id: "dpl_1".to_string(),
            activity_status: DplActivity::Queued,
            error_status: DplErrStatus::Retrying,
            target_status: DplTarget::Deployed,
            config_instance_ids: vec!["cfg_inst_1".to_string()],
            cooldown_ends_at: future_cooldown,
            ..Default::default()
        };
        fixture.seed_deployment(seeded).await;

        fixture.seed_cfg_inst_content("cfg_inst_1").await;

        let backend_dep = make_deployment(
            "dpl_1",
            cfg_inst_args(&fixture, &["cfg_inst_1", "cfg_inst_2"]),
        );
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        let result = fixture.sync().await;
        let wait = result.unwrap();
        assert!(
            wait.is_some(),
            "should return Some(wait) for deployment in cooldown"
        );
        assert!(wait.unwrap() > TimeDelta::zero(), "wait should be positive");
    }

    #[tokio::test]
    async fn multiple_deployments_min_wait_returned() {
        let fixture = Fixture::new("sync_min_wait").await;

        let cooldown_a = Utc::now() + TimeDelta::seconds(30);
        let seeded_a = models::Deployment {
            id: "dpl_a".to_string(),
            activity_status: DplActivity::Queued,
            error_status: DplErrStatus::Retrying,
            target_status: DplTarget::Deployed,
            config_instance_ids: vec!["cfg_inst_a".to_string()],
            cooldown_ends_at: cooldown_a,
            ..Default::default()
        };
        fixture.seed_deployment(seeded_a).await;

        let cooldown_b = Utc::now() + TimeDelta::seconds(120);
        let seeded_b = models::Deployment {
            id: "dpl_b".to_string(),
            activity_status: DplActivity::Deployed,
            error_status: DplErrStatus::Retrying,
            target_status: DplTarget::Archived,
            config_instance_ids: vec!["cfg_inst_b".to_string()],
            cooldown_ends_at: cooldown_b,
            ..Default::default()
        };
        fixture.seed_deployment(seeded_b).await;

        fixture.seed_cfg_inst_content("cfg_inst_a").await;
        fixture.seed_cfg_inst_content("cfg_inst_b").await;

        // lint:allow(funccomment) — different targets avoid ConflictingDeployments
        let backend_a = make_deployment("dpl_a", cfg_inst_args(&fixture, &["cfg_inst_a"]));
        let backend_b = make_archived_dpl("dpl_b", cfg_inst_args(&fixture, &["cfg_inst_b"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_a.clone(), backend_b.clone()]));

        let result = fixture.sync().await;
        let wait = result.unwrap();
        assert!(
            wait.is_some(),
            "should return Some(wait) when deployments are in cooldown"
        );
        let wait = wait.unwrap();
        assert!(
            wait <= TimeDelta::seconds(31),
            "wait should be ~30s (the minimum), got: {wait}"
        );
        assert!(wait > TimeDelta::zero(), "wait should be positive");
    }
}

pub mod apply_failure {
    use super::*;
    use miru_daemon::deploy::errors::DeployErr;

    #[tokio::test]
    async fn conflicting_deployments() {
        let fixture = Fixture::new("apply_conflicting").await;
        let dpl_1 = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        let dpl_2 = make_deployment("dpl_2", cfg_inst_args(&fixture, &["cfg_inst_2"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![dpl_1.clone(), dpl_2.clone()]));

        let err = fixture.sync().await.unwrap_err();
        let has_conflict = matches!(
            &err,
            SyncErr::SyncErrors(sync_errs) if sync_errs.errors.iter().any(|err|
                matches!(err, SyncErr::DeployErr(deploy_err) if matches!(deploy_err.as_ref(), DeployErr::ConflictingDeployments(_)))
            )
        );
        assert!(
            has_conflict,
            "expected ConflictingDeployments error, got: {err:?}"
        );
    }

    #[tokio::test]
    async fn content_missing_triggers_retrying() {
        let fixture = Fixture::new("apply_content_missing").await;
        let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
        fixture
            .http_client
            .set_get_cfg_inst_content(|_id| Err(app_err()));

        fixture.sync().await.unwrap_err();

        let cached = read_deployment(&fixture.deployment_stor, "dpl_1").await;
        assert_eq!(
            cached.error_status,
            DplErrStatus::Retrying,
            "FSM should transition to Retrying on deploy error"
        );
        assert!(cached.attempts > 0, "attempts should be bumped");
        assert!(
            cached.cooldown_ends_at > DateTime::<Utc>::UNIX_EPOCH,
            "cooldown should be set"
        );
    }
}

mod apply_error_isolation {
    use super::*;

    #[tokio::test]
    async fn apply_error_does_not_fail_sync() {
        let fixture = Fixture::new("apply_err_no_sync_err").await;

        let bad_cfg = vec![CfgInstArgs {
            id: "cfg_inst_bad".to_string(),
            filepath: "/nonexistent/dir/file.json".to_string(),
        }];
        let backend_dep = make_deployment("dpl_bad", bad_cfg);
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
        fixture
            .http_client
            .set_get_cfg_inst_content(|_id| Ok(r#"{"key":"val"}"#.to_string()));

        let result = fixture.sync().await;
        assert!(result.is_ok(), "sync should succeed despite apply error");

        let cached = read_deployment(&fixture.deployment_stor, "dpl_bad").await;
        assert_eq!(cached.error_status, DplErrStatus::Retrying);
        assert!(cached.attempts > 0, "attempts should be bumped");
    }

    #[tokio::test]
    async fn apply_error_still_pushes_retrying_status() {
        let fixture = Fixture::new("apply_err_push_status").await;

        let bad_cfg = vec![CfgInstArgs {
            id: "cfg_inst_bad".to_string(),
            filepath: "/nonexistent/dir/file.json".to_string(),
        }];
        let backend_dep = make_deployment("dpl_bad", bad_cfg);
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
        fixture
            .http_client
            .set_get_cfg_inst_content(|_id| Ok(r#"{"key":"val"}"#.to_string()));

        fixture.sync().await.unwrap();

        let bodies = push_bodies(&fixture.http_client.requests());
        assert_eq!(bodies.len(), 1);
        assert_eq!(
            bodies[0].error_status,
            Some(BackendErrorStatus::DEPLOYMENT_ERROR_STATUS_RETRYING)
        );
    }
}

mod push_success {
    use super::*;

    #[tokio::test]
    async fn sends_dirty_deployments() {
        let fixture = Fixture::new("sync_push").await;
        let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        fixture.sync().await.unwrap();
        assert!(
            fixture.http_client.call_count(Call::UpdateDeployment) == 1,
            "push should send UpdateDeployment for dirty deployments"
        );

        fixture.sync().await.unwrap();
        assert!(
            fixture.http_client.call_count(Call::UpdateDeployment) == 1,
            "push should not send UpdateDeployment for clean deployments"
        );
    }

    #[tokio::test]
    async fn dirty_flag_preserved_on_failure() {
        let fixture = Fixture::new("sync_push_dirty_preserved").await;
        let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
        fixture.http_client.set_update_deployment(|| Err(app_err()));

        fixture.sync().await.unwrap_err();
        let first_sync_calls = fixture.http_client.call_count(Call::UpdateDeployment);
        assert_eq!(
            first_sync_calls, 1,
            "first sync should attempt one deployment push"
        );

        assert_eq!(
            fixture.dirty_ids().await,
            ["dpl_1"],
            "deployment should still be dirty after push failure"
        );

        fixture
            .http_client
            .set_update_deployment(|| Ok(BackendDeployment::default()));
        fixture.sync().await.expect("second sync should succeed");
        assert_eq!(
            fixture.http_client.call_count(Call::UpdateDeployment),
            first_sync_calls + 1,
            "second sync should retry deployment push exactly once"
        );

        assert!(
            fixture.dirty_ids().await.is_empty(),
            "deployment should be clean after successful push"
        );
    }

    #[tokio::test]
    async fn successful_push_clears_dirty_flag() {
        let fixture = Fixture::new("sync_push_clears_dirty").await;
        let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        fixture.sync().await.unwrap();

        assert!(
            fixture.dirty_ids().await.is_empty(),
            "deployment should be clean after successful push"
        );
    }
}

mod push_failure {
    use super::*;

    #[tokio::test]
    async fn error_accumulation() {
        let fixture = Fixture::new("sync_push_err").await;
        let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
        fixture.http_client.set_update_deployment(|| Err(app_err()));

        let err = fixture.sync().await.unwrap_err();
        assert!(
            matches!(err, SyncErr::SyncErrors(_)),
            "error should be SyncErrors"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn retries_on_network_error() {
        let fixture = Fixture::new("push_retry_network").await;
        let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        let push_count = AtomicUsize::new(0);
        fixture.http_client.set_update_deployment(move || {
            let call_index = push_count.fetch_add(1, Ordering::SeqCst);
            if call_index < 2 {
                Err(network_err())
            } else {
                Ok(BackendDeployment::default())
            }
        });

        fixture.sync().await.unwrap();

        assert_eq!(fixture.http_client.call_count(Call::UpdateDeployment), 3);
    }

    #[tokio::test]
    async fn no_retry_on_app_error() {
        let fixture = Fixture::new("push_no_retry_app").await;
        let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
        fixture.http_client.set_update_deployment(|| Err(app_err()));

        fixture.sync().await.unwrap_err();

        assert_eq!(
            fixture.http_client.call_count(Call::UpdateDeployment),
            1,
            "app errors should not be retried"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn exhausts_retries() {
        let fixture = Fixture::new("push_retry_exhaust").await;
        let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
        fixture
            .http_client
            .set_update_deployment(|| Err(network_err()));

        fixture.sync().await.unwrap_err();

        assert_eq!(
            fixture.http_client.call_count(Call::UpdateDeployment),
            3,
            "should make 3 total attempts before giving up"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn pushes_run_concurrently() {
        let fixture = Fixture::new("push_concurrent").await;
        let dpls = vec![
            make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"])),
            make_archived_dpl("dpl_2", cfg_inst_args(&fixture, &["cfg_inst_2"])),
            make_archived_dpl("dpl_3", cfg_inst_args(&fixture, &["cfg_inst_3"])),
            make_archived_dpl("dpl_4", cfg_inst_args(&fixture, &["cfg_inst_4"])),
        ];
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(dpls.clone()));
        fixture
            .http_client
            .set_update_deployment(|| Err(network_err()));

        let start = tokio::time::Instant::now();
        fixture.sync().await.unwrap_err();

        let elapsed = start.elapsed();
        assert!(
            elapsed < Duration::from_secs(3),
            "pushes should overlap: one at a time takes at least 4s, took {elapsed:?}"
        );
        assert_eq!(
            fixture.http_client.call_count(Call::UpdateDeployment),
            12,
            "each push should make 3 attempts"
        );
    }

    #[tokio::test]
    async fn multiple_deployments_push_partial_failure() {
        let fixture = Fixture::new("push_partial_multi").await;

        let dpl_deploy = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        let dpl_archive = make_archived_dpl("dpl_2", cfg_inst_args(&fixture, &["cfg_inst_2"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![dpl_deploy.clone(), dpl_archive.clone()]));
        fixture
            .http_client
            .set_get_cfg_inst_content(|_id| Ok("{}".to_string()));

        fail_first_push(&fixture.http_client);

        fixture.sync().await.unwrap_err();
        assert_eq!(
            fixture.http_client.call_count(Call::UpdateDeployment),
            2,
            "both deployments should attempt push"
        );

        assert_eq!(
            fixture.dirty_ids().await.len(),
            1,
            "exactly one deployment should remain dirty after partial push failure"
        );

        fixture.sync().await.expect("second sync should succeed");
        assert_eq!(
            fixture.http_client.call_count(Call::UpdateDeployment),
            3,
            "second sync should push only the previously-failed deployment (2 + 1 = 3 total)"
        );

        assert!(fixture.dirty_ids().await.is_empty(), "all should be clean");
    }

    fn fail_first_push(http_client: &MockClient) {
        let push_count = AtomicUsize::new(0);
        http_client.set_update_deployment(move || {
            let call_index = push_count.fetch_add(1, Ordering::SeqCst);
            if call_index == 0 {
                Err(app_err())
            } else {
                Ok(BackendDeployment::default())
            }
        });
    }
}

mod cross_phase {
    use super::*;

    #[tokio::test]
    async fn target_status_change_triggers_archive() {
        let fixture = Fixture::new("cross_target_archive").await;

        let seeded = models::Deployment {
            id: "dpl_1".to_string(),
            activity_status: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            target_status: DplTarget::Deployed,
            config_instance_ids: vec!["cfg_inst_1".to_string()],
            ..Default::default()
        };
        fixture.seed_deployment(seeded).await;

        fixture.seed_cfg_inst_content("cfg_inst_1").await;

        let backend_dep = make_archived_dpl("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        fixture.sync().await.unwrap();

        let cached = read_deployment(&fixture.deployment_stor, "dpl_1").await;
        assert_eq!(cached.activity_status, DplActivity::Archived);
        assert_eq!(cached.target_status, DplTarget::Archived);
        assert_eq!(cached.error_status, DplErrStatus::None);

        assert_eq!(fixture.http_client.call_count(Call::UpdateDeployment), 1);

        let bodies = push_bodies(&fixture.http_client.requests());
        assert_eq!(bodies.len(), 1);
        assert_eq!(
            bodies[0].activity_status,
            Some(BackendActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_ARCHIVED)
        );
        assert_eq!(
            bodies[0].error_status,
            Some(BackendErrorStatus::DEPLOYMENT_ERROR_STATUS_NONE)
        );
    }

    #[tokio::test]
    async fn recovery_clears_error_status_and_pushes() {
        let fixture = Fixture::new("cross_recovery_push").await;

        let seeded = models::Deployment {
            id: "dpl_1".to_string(),
            activity_status: DplActivity::Queued,
            error_status: DplErrStatus::Retrying,
            target_status: DplTarget::Deployed,
            config_instance_ids: vec!["cfg_inst_1".to_string()],
            release_id: "dpl_1_rel".to_string(),
            attempts: 3,
            ..Default::default()
        };
        fixture.seed_deployment(seeded).await;

        fixture.seed_cfg_inst_content("cfg_inst_1").await;

        let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        fixture.sync().await.unwrap();

        let cached = read_deployment(&fixture.deployment_stor, "dpl_1").await;
        assert_eq!(cached.activity_status, DplActivity::Deployed);
        assert_eq!(cached.error_status, DplErrStatus::None);
        assert_eq!(cached.attempts, 0);

        assert_eq!(fixture.http_client.call_count(Call::UpdateDeployment), 1);

        let bodies = push_bodies(&fixture.http_client.requests());
        assert_eq!(bodies.len(), 1);
        assert_eq!(
            bodies[0].activity_status,
            Some(BackendActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_DEPLOYED)
        );
        assert_eq!(
            bodies[0].error_status,
            Some(BackendErrorStatus::DEPLOYMENT_ERROR_STATUS_NONE)
        );
    }

    #[tokio::test]
    async fn apply_error_pushes_retrying_status() {
        let fixture = Fixture::new("cross_error_retrying_push").await;

        let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        fixture
            .http_client
            .set_get_cfg_inst_content(|_id| Err(app_err()));

        fixture.sync().await.unwrap_err();

        let cached = read_deployment(&fixture.deployment_stor, "dpl_1").await;
        assert_eq!(cached.error_status, DplErrStatus::Retrying);
        assert!(cached.attempts > 0, "attempts should be bumped");

        assert_eq!(fixture.http_client.call_count(Call::UpdateDeployment), 1);

        let bodies = push_bodies(&fixture.http_client.requests());
        assert_eq!(bodies.len(), 1);
        assert_eq!(
            bodies[0].activity_status,
            Some(BackendActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_QUEUED)
        );
        assert_eq!(
            bodies[0].error_status,
            Some(BackendErrorStatus::DEPLOYMENT_ERROR_STATUS_RETRYING)
        );
    }
}

mod idempotency {
    use super::*;

    #[tokio::test]
    async fn double_sync_does_not_duplicate_stores() {
        let fixture = Fixture::new("sync_idempotent").await;
        let dpl = make_deployment_with_release(
            "dpl_1",
            cfg_inst_args(&fixture, &["cfg_inst_1"]),
            "rel_1",
            Some("gc_1"),
        );
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![dpl.clone()]));
        fixture
            .http_client
            .set_get_cfg_inst_content(|_id| Ok("content".to_string()));

        fixture.sync().await.unwrap();
        assert_deployment_stored(&fixture.deployment_stor, "dpl_1").await;
        assert_cfg_inst_stored(&fixture.cfg_inst_stor, "cfg_inst_1").await;
        assert_release_stored(&fixture.release_stor, "rel_1").await;
        assert_git_commit_stored(&fixture.git_commit_stor, "gc_1").await;

        fixture.sync().await.unwrap();

        let dpls = fixture.deployment_stor.values().await.unwrap();
        assert_eq!(dpls.len(), 1, "deployments should not duplicate");

        let cis = fixture.cfg_inst_stor.values().await.unwrap();
        assert_eq!(cis.len(), 1, "config instances should not duplicate");

        let rls = fixture.release_stor.values().await.unwrap();
        assert_eq!(rls.len(), 1, "releases should not duplicate");

        let gcs = fixture.git_commit_stor.values().await.unwrap();
        assert_eq!(gcs.len(), 1, "git commits should not duplicate");
    }

    #[tokio::test]
    async fn double_sync_does_not_duplicate_events() {
        let fixture = Fixture::new("sync_idempotent_events").await;
        let dpl = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![dpl.clone()]));

        fixture.sync().await.unwrap();
        let events_after_first = fixture.event_hub.replay_after(0).await.unwrap();
        assert_eq!(
            events_after_first.len(),
            1,
            "first sync should emit exactly 1 event"
        );

        fixture.sync().await.unwrap();
        let events_after_second = fixture.event_hub.replay_after(0).await.unwrap();
        assert_eq!(
            events_after_second.len(),
            1,
            "second sync should NOT emit another event, got {} total",
            events_after_second.len()
        );
    }
}

mod event_emission {
    use super::*;
    use miru_daemon::events::model::{DEPLOYMENT_DEPLOYED, DEPLOYMENT_REMOVED};

    #[tokio::test]
    async fn deployed_deployment_emits_deployed_event() {
        let fixture = Fixture::new("evt_deployed").await;
        let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        fixture.sync().await.unwrap();

        let events = fixture.event_hub.replay_after(0).await.unwrap();
        assert_eq!(events.len(), 1, "should emit exactly 1 event");
        assert_eq!(events[0].event_type, DEPLOYMENT_DEPLOYED);
        assert_eq!(events[0].data["deployment_id"], "dpl_1");
        assert_eq!(events[0].data["activity_status"], "deployed");
    }

    #[tokio::test]
    async fn archived_deployment_emits_removed_event() {
        let fixture = Fixture::new("evt_archived").await;

        let seeded = models::Deployment {
            id: "dpl_1".to_string(),
            activity_status: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            target_status: DplTarget::Deployed,
            config_instance_ids: vec!["cfg_inst_1".to_string()],
            ..Default::default()
        };
        fixture.seed_deployment(seeded).await;
        fixture.seed_cfg_inst_content("cfg_inst_1").await;

        let backend_dep = make_archived_dpl("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        fixture.sync().await.unwrap();

        let events = fixture.event_hub.replay_after(0).await.unwrap();
        assert_eq!(events.len(), 1, "should emit exactly 1 event");
        assert_eq!(events[0].event_type, DEPLOYMENT_REMOVED);
        assert_eq!(events[0].data["deployment_id"], "dpl_1");
        assert_eq!(events[0].data["activity_status"], "archived");
    }

    #[tokio::test]
    async fn non_actionable_deployment_emits_no_events() {
        let fixture = Fixture::new("evt_non_actionable").await;

        let future_cooldown = Utc::now() + chrono::TimeDelta::seconds(3600);
        let seeded = models::Deployment {
            id: "dpl_1".to_string(),
            activity_status: DplActivity::Queued,
            error_status: DplErrStatus::Retrying,
            target_status: DplTarget::Deployed,
            config_instance_ids: vec!["cfg_inst_1".to_string()],
            cooldown_ends_at: future_cooldown,
            ..Default::default()
        };
        fixture.seed_deployment(seeded).await;
        fixture.seed_cfg_inst_content("cfg_inst_1").await;

        let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        fixture.sync().await.unwrap();

        let events = fixture.event_hub.replay_after(0).await.unwrap();
        assert!(
            events.is_empty(),
            "non-actionable deployment should emit no events"
        );
    }

    #[tokio::test]
    async fn failed_apply_emits_no_events() {
        let fixture = Fixture::new("evt_failed_apply").await;

        let dpl_1 = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        let dpl_2 = make_deployment("dpl_2", cfg_inst_args(&fixture, &["cfg_inst_2"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![dpl_1.clone(), dpl_2.clone()]));

        let _ = fixture.sync().await;

        let events = fixture.event_hub.replay_after(0).await.unwrap();
        assert!(
            events.is_empty(),
            "failed apply should emit no events, got {} events",
            events.len()
        );
    }

    #[tokio::test]
    async fn deployed_event_data_includes_timestamps() {
        let fixture = Fixture::new("evt_timestamps").await;
        let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        fixture.sync().await.unwrap();

        let events = fixture.event_hub.replay_after(0).await.unwrap();
        assert_eq!(events.len(), 1);

        assert!(
            events[0].data["deployed_at"].is_string(),
            "deployed_at should be a string timestamp, got: {}",
            events[0].data["deployed_at"]
        );
        assert_eq!(events[0].data["target_status"], "deployed");
    }

    #[tokio::test]
    async fn multiple_deployments_emit_multiple_events() {
        let fixture = Fixture::new("evt_multi").await;

        let seeded = models::Deployment {
            id: "dpl_2".to_string(),
            activity_status: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            target_status: DplTarget::Deployed,
            config_instance_ids: vec!["cfg_inst_2".to_string()],
            ..Default::default()
        };
        fixture.seed_deployment(seeded).await;
        fixture.seed_cfg_inst_content("cfg_inst_2").await;

        let dpl_deploy = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        let dpl_archive = make_archived_dpl("dpl_2", cfg_inst_args(&fixture, &["cfg_inst_2"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![dpl_deploy.clone(), dpl_archive.clone()]));

        fixture.sync().await.unwrap();

        let events = fixture.event_hub.replay_after(0).await.unwrap();
        assert_eq!(events.len(), 2, "should emit 2 events");

        let types: Vec<&str> = events
            .iter()
            .map(|event| event.event_type.as_str())
            .collect();
        assert!(
            types.contains(&DEPLOYMENT_DEPLOYED),
            "should contain deployed event"
        );
        assert!(
            types.contains(&DEPLOYMENT_REMOVED),
            "should contain removed event"
        );
    }

    #[tokio::test]
    async fn steady_state_deployment_emits_no_events() {
        let fixture = Fixture::new("evt_steady_state").await;

        let seeded = models::Deployment {
            id: "dpl_1".to_string(),
            activity_status: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            target_status: DplTarget::Deployed,
            config_instance_ids: vec!["cfg_inst_1".to_string()],
            ..Default::default()
        };
        fixture.seed_deployment(seeded).await;
        fixture.seed_cfg_inst_content("cfg_inst_1").await;

        let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
        fixture
            .http_client
            .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));

        fixture.sync().await.unwrap();

        let events = fixture.event_hub.replay_after(0).await.unwrap();
        assert!(
            events.is_empty(),
            "steady-state deployment should emit no events, got {} events",
            events.len()
        );
    }
}
