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

    async fn seed_for_deploy(&self, id: &str, cfg_insts: &[&ConfigInstance]) {
        let ids = cfg_insts
            .iter()
            .map(|cfg_inst| cfg_inst.id.clone())
            .collect();
        let dpl = make_deployment(id, DplTarget::Deployed, DplActivity::Queued, ids);
        self.seed_deployment(&dpl).await;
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
}

// ================================= HELPERS ===================================== //
fn make_cfg_inst(filepath: String) -> ConfigInstance {
    ConfigInstance {
        filepath,
        ..Default::default()
    }
}

fn make_file_rule(id: &str, glob: &str) -> FileRule {
    FileRule {
        id: id.to_string(),
        source: FileRuleSource {
            glob: glob.to_string(),
            stability_window_secs: 0,
        },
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

async fn assert_file_content(filepath: &str, expected: &str) {
    let content = files::read_string(&File::new(filepath)).await.unwrap();
    assert_eq!(content, expected);
}

// ================================= TESTS ======================================= //
mod find_target_deployed {
    use super::*;

    #[tokio::test]
    async fn empty_store() {
        let fixture = Fixture::new().await;
        let outcomes = fixture.apply().await.unwrap();
        assert!(outcomes.is_empty());
    }

    #[tokio::test]
    async fn conflicting_deployments() {
        let fixture = Fixture::new().await;

        let ci1 = make_cfg_inst(fixture.fixture_path("a.json"));
        let ci2 = make_cfg_inst(fixture.fixture_path("b.json"));
        fixture.seed_cfg_inst(&ci1, "{}".into()).await;
        fixture.seed_cfg_inst(&ci2, "{}".into()).await;

        let deployment1 = make_deployment(
            "dpl-1",
            DplTarget::Deployed,
            DplActivity::Queued,
            vec![ci1.id.clone()],
        );
        let deployment2 = make_deployment(
            "dpl-2",
            DplTarget::Deployed,
            DplActivity::Queued,
            vec![ci2.id.clone()],
        );
        fixture.seed_deployment(&deployment1).await;
        fixture.seed_deployment(&deployment2).await;

        match fixture.apply().await {
            Ok(_) => panic!("expected ConflictingDeployments error, got Ok"),
            Err(DeployErr::ConflictingDeployments(err)) => {
                assert_eq!(err.ids.len(), 2);
                assert!(err.ids.contains(&"dpl-1".to_string()));
                assert!(err.ids.contains(&"dpl-2".to_string()));
            }
            Err(other) => panic!("expected ConflictingDeployments, got: {other:?}"),
        }
    }

    #[tokio::test]
    async fn failed_deployment_excluded() {
        let fixture = Fixture::new().await;

        let mut dpl = make_deployment(
            "dpl-failed",
            DplTarget::Deployed,
            DplActivity::Queued,
            vec![],
        );
        dpl.error_status = DplErrStatus::Failed;
        fixture.seed_deployment(&dpl).await;

        let outcomes = fixture.apply().await.unwrap();
        assert!(
            outcomes.is_empty(),
            "find_target_deployed should exclude a failed deployment"
        );
    }

    #[tokio::test]
    async fn failed_deployment_does_not_conflict_with_healthy() {
        let fixture = Fixture::new().await;

        let cfg_inst = make_cfg_inst(fixture.fixture_path("healthy.json"));
        fixture
            .seed_cfg_inst(&cfg_inst, "healthy-content".into())
            .await;

        let healthy = make_deployment(
            "dpl-healthy",
            DplTarget::Deployed,
            DplActivity::Queued,
            vec![cfg_inst.id.clone()],
        );
        let mut failed = make_deployment(
            "dpl-failed",
            DplTarget::Deployed,
            DplActivity::Queued,
            vec![],
        );
        failed.error_status = DplErrStatus::Failed;

        fixture.seed_deployment(&healthy).await;
        fixture.seed_deployment(&failed).await;

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-healthy".into(),
                activity: DplActivity::Deployed,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );

        let file = File::new(&cfg_inst.filepath);
        assert!(
            file.exists(),
            "healthy deployment file should exist on disk"
        );
        assert_eq!(files::read_string(&file).await.unwrap(), "healthy-content");
    }
}

mod deploy_success {
    use super::*;

    #[tokio::test]
    async fn single_queued_to_deployed() {
        let fixture = Fixture::new().await;

        let cfg_inst = make_cfg_inst(fixture.fixture_path("test/filepath.json"));
        fixture
            .seed_cfg_inst(&cfg_inst, r#"{"speed": 4}"#.into())
            .await;

        let dpl = make_deployment(
            "dpl-1",
            DplTarget::Deployed,
            DplActivity::Queued,
            vec![cfg_inst.id.clone()],
        );
        fixture.seed_deployment(&dpl).await;

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-1".into(),
                activity: DplActivity::Deployed,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );

        let file = File::new(&cfg_inst.filepath);
        assert!(file.exists(), "deployed file should exist on disk");
        let content = files::read_string(&file).await.unwrap();
        assert_eq!(content, r#"{"speed": 4}"#);
    }

    #[tokio::test]
    async fn multiple_config_instances() {
        let fixture = Fixture::new().await;

        let ci1 = make_cfg_inst(fixture.fixture_path("a.json"));
        let ci2 = make_cfg_inst(fixture.fixture_path("b.yaml"));
        let ci3 = make_cfg_inst(fixture.fixture_path("nested/c.toml"));
        let ci4 = make_cfg_inst(fixture.fixture_path("a/super/nested/file.txt"));
        fixture.seed_cfg_inst(&ci1, "content-a".into()).await;
        fixture.seed_cfg_inst(&ci2, "content-b".into()).await;
        fixture.seed_cfg_inst(&ci3, "content-c".into()).await;
        fixture.seed_cfg_inst(&ci4, "content-d".into()).await;

        let dpl = make_deployment(
            "dpl-multi",
            DplTarget::Deployed,
            DplActivity::Queued,
            vec![
                ci1.id.clone(),
                ci2.id.clone(),
                ci3.id.clone(),
                ci4.id.clone(),
            ],
        );
        fixture.seed_deployment(&dpl).await;

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-multi".into(),
                activity: DplActivity::Deployed,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );

        assert_file_content(&ci1.filepath, "content-a").await;
        assert_file_content(&ci2.filepath, "content-b").await;
        assert_file_content(&ci3.filepath, "content-c").await;
        assert_file_content(&ci4.filepath, "content-d").await;
    }

    #[tokio::test]
    async fn from_archived_activity() {
        let fixture = Fixture::new().await;

        let cfg_inst = make_cfg_inst(fixture.fixture_path("re-deploy.json"));
        fixture.seed_cfg_inst(&cfg_inst, "re-deployed".into()).await;

        let dpl = make_deployment(
            "dpl-redeploy",
            DplTarget::Deployed,
            DplActivity::Archived,
            vec![cfg_inst.id.clone()],
        );
        fixture.seed_deployment(&dpl).await;

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-redeploy".into(),
                activity: DplActivity::Deployed,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );
    }

    #[tokio::test]
    async fn replacement_removes_old_keeps_shared_creates_new() {
        let fixture = Fixture::new().await;

        let ci_old_only = make_cfg_inst(fixture.fixture_path("old-only.json"));
        let ci_shared = make_cfg_inst(fixture.fixture_path("shared.json"));
        let ci_new_only = make_cfg_inst(fixture.fixture_path("new-only.json"));
        fixture
            .seed_cfg_inst(&ci_old_only, r#"{"file": "x"}"#.into())
            .await;
        fixture
            .seed_cfg_inst(&ci_shared, r#"{"file": "y-old"}"#.into())
            .await;
        fixture
            .seed_cfg_inst(&ci_new_only, r#"{"file": "z"}"#.into())
            .await;

        fixture.deploy("dpl-a", &[&ci_old_only, &ci_shared]).await;

        fixture
            .seed_cfg_inst_content(&ci_shared, r#"{"file": "y-new"}"#.into())
            .await;

        fixture
            .seed_for_deploy("dpl-b", &[&ci_shared, &ci_new_only])
            .await;
        fixture
            .seed_for_removal("dpl-a", &[&ci_old_only, &ci_shared])
            .await;

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 2);

        let old_only = File::new(&ci_old_only.filepath);
        let shared = File::new(&ci_shared.filepath);
        let new_only = File::new(&ci_new_only.filepath);

        assert!(
            !old_only.path().exists(),
            "old-only file should be deleted after replacement"
        );

        assert!(shared.path().exists(), "shared file should survive");
        assert_file_content(&ci_shared.filepath, r#"{"file": "y-new"}"#).await;

        assert!(new_only.path().exists(), "new-only file should be created");
        assert_file_content(&ci_new_only.filepath, r#"{"file": "z"}"#).await;
    }
}

mod deploy_errors {
    use super::*;

    #[tokio::test]
    async fn empty_config_instances() {
        let fixture = Fixture::new().await;

        let dpl = make_deployment(
            "dpl-empty",
            DplTarget::Deployed,
            DplActivity::Queued,
            vec![],
        );
        fixture.seed_deployment(&dpl).await;

        fixture
            .seed_deployment(&make_deployment(
                "dpl-to-remove",
                DplTarget::Archived,
                DplActivity::Deployed,
                vec![],
            ))
            .await;

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-empty".into(),
                activity: DplActivity::Queued,
                error_status: DplErrStatus::Retrying,
                attempts: 1,
                has_error: true,
                has_wait: true,
                in_cooldown: true,
                transitioned: true,
            }
        );
        assert!(matches!(
            outcomes[0].error,
            Some(DeployErr::EmptyConfigInstances(_))
        ));
    }

    #[tokio::test]
    async fn missing_config_instance_index_entry() {
        let fixture = Fixture::new().await;

        let dpl = make_deployment(
            "dpl-missing-index-entry",
            DplTarget::Deployed,
            DplActivity::Queued,
            vec!["non-existent-ci-id".to_string()],
        );
        fixture.seed_deployment(&dpl).await;

        fixture
            .seed_deployment(&make_deployment(
                "dpl-to-remove",
                DplTarget::Archived,
                DplActivity::Deployed,
                vec![],
            ))
            .await;

        let result = fixture.apply().await;
        assert!(
            matches!(result, Err(DeployErr::CacheErr(_))),
            "read_cfg_insts should fail before any deployment is attempted"
        );
    }

    #[tokio::test]
    async fn missing_content() {
        let fixture = Fixture::new().await;

        let cfg_inst = make_cfg_inst(fixture.fixture_path("test/filepath.json"));
        fixture.seed_cfg_inst_index_only(&cfg_inst).await;

        let dpl = make_deployment(
            "dpl-no-content",
            DplTarget::Deployed,
            DplActivity::Queued,
            vec![cfg_inst.id.clone()],
        );
        fixture.seed_deployment(&dpl).await;

        fixture
            .seed_deployment(&make_deployment(
                "dpl-to-remove",
                DplTarget::Archived,
                DplActivity::Deployed,
                vec![],
            ))
            .await;

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-no-content".into(),
                activity: DplActivity::Queued,
                error_status: DplErrStatus::Retrying,
                attempts: 1,
                has_error: true,
                has_wait: true,
                in_cooldown: true,
                transitioned: true,
            }
        );
        assert!(matches!(outcomes[0].error, Some(DeployErr::CacheErr(_))));
    }

    #[tokio::test]
    async fn deploy_error_preserves_old_deployment_files() {
        let fixture = Fixture::new().await;

        let ci_old = make_cfg_inst(fixture.fixture_path("old-config.json"));
        fixture
            .seed_cfg_inst(&ci_old, r#"{"old": true}"#.into())
            .await;

        fixture.deploy("dpl-old", &[&ci_old]).await;

        let old_file = File::new(&ci_old.filepath);
        assert!(
            old_file.exists(),
            "old file should exist after initial deploy"
        );

        let ci_new = make_cfg_inst(fixture.fixture_path("new-config.json"));
        fixture.seed_cfg_inst_index_only(&ci_new).await;

        fixture.seed_for_deploy("dpl-new", &[&ci_new]).await;

        fixture.seed_for_removal("dpl-old", &[&ci_old]).await;

        let outcomes = fixture.apply().await.unwrap();

        assert_eq!(
            outcomes.len(),
            1,
            "the removal should be skipped because the deploy failed"
        );
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-new".into(),
                activity: DplActivity::Queued,
                error_status: DplErrStatus::Retrying,
                attempts: 1,
                has_error: true,
                has_wait: true,
                in_cooldown: true,
                transitioned: true,
            }
        );
        assert!(matches!(outcomes[0].error, Some(DeployErr::CacheErr(_))));

        assert!(
            old_file.exists(),
            "old deployment file should survive when the new deploy fails"
        );
    }

    #[tokio::test]
    async fn config_instance_write_permission_denied() {
        let fixture = Fixture::new().await;

        let locked_dir = fixture.temp_dir.subdir("locked");
        dirs::create(&locked_dir).await.unwrap();
        let _read_only = make_read_only(&locked_dir);

        let cfg_inst = make_cfg_inst(locked_dir.file("config.json").path().display().to_string());
        fixture
            .seed_cfg_inst(&cfg_inst, r#"{"locked": true}"#.into())
            .await;

        let dpl = make_deployment(
            "dpl-inaccessible-dest",
            DplTarget::Deployed,
            DplActivity::Queued,
            vec![cfg_inst.id.clone()],
        );
        fixture.seed_deployment(&dpl).await;

        fixture
            .seed_deployment(&make_deployment(
                "dpl-to-remove",
                DplTarget::Archived,
                DplActivity::Deployed,
                vec![],
            ))
            .await;

        let outcomes = fixture.apply().await.unwrap();

        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-inaccessible-dest".into(),
                activity: DplActivity::Queued,
                error_status: DplErrStatus::Retrying,
                attempts: 1,
                has_error: true,
                has_wait: true,
                in_cooldown: true,
                transitioned: true,
            }
        );
        assert!(matches!(
            outcomes[0].error,
            Some(DeployErr::WriteAccessDenied(_))
        ));
    }

    #[tokio::test]
    async fn error_bumps_attempts_and_sets_cooldown() {
        let fixture = Fixture::new().await;

        let mut dpl = make_deployment(
            "dpl-attempts",
            DplTarget::Deployed,
            DplActivity::Queued,
            vec![],
        );
        dpl.attempts = 3;
        fixture.seed_deployment(&dpl).await;

        fixture
            .seed_deployment(&make_deployment(
                "dpl-to-remove",
                DplTarget::Archived,
                DplActivity::Deployed,
                vec![],
            ))
            .await;

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-attempts".into(),
                activity: DplActivity::Queued,
                error_status: DplErrStatus::Retrying,
                attempts: 4,
                has_error: true,
                has_wait: true,
                in_cooldown: true,
                transitioned: true,
            }
        );
        assert!(matches!(
            outcomes[0].error,
            Some(DeployErr::EmptyConfigInstances(_))
        ));
    }

    #[tokio::test]
    async fn max_retries_exceeded_enters_failed() {
        let fixture = Fixture::new().await;

        let dpl = make_deployment(
            "dpl-maxed",
            DplTarget::Deployed,
            DplActivity::Queued,
            vec![],
        );
        fixture.seed_deployment(&dpl).await;

        fixture
            .seed_deployment(&make_deployment(
                "dpl-to-remove",
                DplTarget::Archived,
                DplActivity::Deployed,
                vec![],
            ))
            .await;

        let policy = RetryPolicy {
            max_attempts: 1,
            ..RetryPolicy::default()
        };

        let outcomes = fixture.apply_with_retry_policy(policy).await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-maxed".into(),
                activity: DplActivity::Queued,
                error_status: DplErrStatus::Failed,
                attempts: 1,
                has_error: true,
                has_wait: true,
                in_cooldown: true,
                transitioned: true,
            }
        );
        assert!(matches!(
            outcomes[0].error,
            Some(DeployErr::EmptyConfigInstances(_))
        ));
    }

    #[tokio::test]
    async fn archives_processed_on_deploy_failure() {
        let fixture = Fixture::new().await;

        fixture.seed_for_deploy("dpl-target", &[]).await;

        fixture
            .seed_deployment(&make_deployment(
                "dpl-to-archive",
                DplTarget::Archived,
                DplActivity::Queued,
                vec![],
            ))
            .await;

        let outcomes = fixture.apply().await.unwrap();

        assert_eq!(outcomes.len(), 2);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-target".into(),
                activity: DplActivity::Queued,
                error_status: DplErrStatus::Retrying,
                attempts: 1,
                has_error: true,
                has_wait: true,
                in_cooldown: true,
                transitioned: true,
            }
        );
        assert_eq!(
            ComparableOutcome::from(&outcomes[1]),
            ComparableOutcome {
                id: "dpl-to-archive".into(),
                activity: DplActivity::Archived,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );
    }

    #[tokio::test]
    async fn deploy_failure_blocks_removals_but_not_archives() {
        let fixture = Fixture::new().await;

        fixture.seed_for_deploy("dpl-target", &[]).await;

        fixture
            .seed_deployment(&make_deployment(
                "dpl-to-archive",
                DplTarget::Archived,
                DplActivity::Queued,
                vec![],
            ))
            .await;

        fixture.seed_for_removal("dpl-to-remove", &[]).await;

        let outcomes = fixture.apply().await.unwrap();

        assert_eq!(
            outcomes.len(),
            2,
            "a removal is unsafe while the target has failed, so it should be skipped"
        );
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-target".into(),
                activity: DplActivity::Queued,
                error_status: DplErrStatus::Retrying,
                attempts: 1,
                has_error: true,
                has_wait: true,
                in_cooldown: true,
                transitioned: true,
            }
        );
        assert_eq!(
            ComparableOutcome::from(&outcomes[1]),
            ComparableOutcome {
                id: "dpl-to-archive".into(),
                activity: DplActivity::Archived,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );
    }

    #[tokio::test]
    async fn waits_processed_on_deploy_failure() {
        let fixture = Fixture::new().await;

        fixture.seed_for_deploy("dpl-target", &[]).await;

        let mut dpl_wait = make_deployment(
            "dpl-in-cooldown",
            DplTarget::Archived,
            DplActivity::Deployed,
            vec![],
        );
        dpl_wait.set_cooldown(TimeDelta::minutes(60));
        fixture.seed_deployment(&dpl_wait).await;

        let outcomes = fixture.apply().await.unwrap();

        assert_eq!(outcomes.len(), 2);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-target".into(),
                activity: DplActivity::Queued,
                error_status: DplErrStatus::Retrying,
                attempts: 1,
                has_error: true,
                has_wait: true,
                in_cooldown: true,
                transitioned: true,
            }
        );
        assert_eq!(
            ComparableOutcome::from(&outcomes[1]),
            ComparableOutcome {
                id: "dpl-in-cooldown".into(),
                activity: DplActivity::Deployed,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: true,
                in_cooldown: true,
                transitioned: false,
            }
        );
    }
}

mod remove_action {
    use super::*;

    #[tokio::test]
    async fn archived_target_deployed_activity() {
        let fixture = Fixture::new().await;

        let cfg_inst = make_cfg_inst(fixture.fixture_path("remove-me.json"));
        fixture
            .seed_cfg_inst(&cfg_inst, r#"{"old": true}"#.into())
            .await;

        fixture.deploy("dpl-deploy-first", &[&cfg_inst]).await;

        fixture
            .seed_for_removal("dpl-deploy-first", &[&cfg_inst])
            .await;

        let dest = File::new(&cfg_inst.filepath);
        assert!(dest.path().exists(), "file should exist before removal");

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-deploy-first".into(),
                activity: DplActivity::Archived,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );
        assert!(
            !dest.path().exists(),
            "file should be deleted after removal"
        );
    }

    #[tokio::test]
    async fn staged_target_deployed_activity() {
        let fixture = Fixture::new().await;

        let cfg_inst = make_cfg_inst(fixture.fixture_path("staged-remove.json"));
        fixture
            .seed_cfg_inst(&cfg_inst, r#"{"staged": true}"#.into())
            .await;

        fixture.deploy("dpl-staged-remove", &[&cfg_inst]).await;

        let dest = File::new(&cfg_inst.filepath);
        assert!(
            dest.path().exists(),
            "file should exist after initial deploy"
        );

        let dpl = make_deployment(
            "dpl-staged-remove",
            DplTarget::Staged,
            DplActivity::Deployed,
            vec![cfg_inst.id.clone()],
        );
        fixture.seed_deployment(&dpl).await;

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-staged-remove".into(),
                activity: DplActivity::Archived,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );
        assert!(
            !dest.path().exists(),
            "file should be deleted after staged removal"
        );
    }

    #[tokio::test]
    async fn empty_config_instances_is_noop() {
        let fixture = Fixture::new().await;

        let dpl = make_deployment(
            "dpl-empty",
            DplTarget::Archived,
            DplActivity::Deployed,
            vec![],
        );
        fixture.seed_deployment(&dpl).await;

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-empty".into(),
                activity: DplActivity::Archived,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );
    }

    #[tokio::test]
    async fn remove_error_enters_retry() {
        let fixture = Fixture::new().await;

        let cfg_inst = ConfigInstance {
            filepath: "relative/path.json".to_string(),
            ..Default::default()
        };
        fixture.seed_cfg_inst_index_only(&cfg_inst).await;

        let dpl = make_deployment(
            "dpl-remove-err",
            DplTarget::Archived,
            DplActivity::Deployed,
            vec![cfg_inst.id.clone()],
        );
        fixture.seed_deployment(&dpl).await;

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-remove-err".into(),
                activity: DplActivity::Removing,
                error_status: DplErrStatus::Retrying,
                attempts: 1,
                has_error: true,
                has_wait: true,
                in_cooldown: true,
                transitioned: true,
            }
        );
        assert!(matches!(
            outcomes[0].error,
            Some(DeployErr::PathNotAllowed(_))
        ));
    }

    #[tokio::test]
    async fn dont_remove_protects_shared_files() {
        let fixture = Fixture::new().await;

        let ci_shared = make_cfg_inst(fixture.fixture_path("shared.json"));
        fixture
            .seed_cfg_inst(&ci_shared, r#"{"shared": true}"#.into())
            .await;
        let ci_old = make_cfg_inst(fixture.fixture_path("old-only.json"));
        fixture
            .seed_cfg_inst(&ci_old, r#"{"old": true}"#.into())
            .await;

        fixture.deploy("dpl-old", &[&ci_shared, &ci_old]).await;

        fixture.seed_for_deploy("dpl-new", &[&ci_shared]).await;
        fixture
            .seed_for_removal("dpl-old", &[&ci_shared, &ci_old])
            .await;

        let shared_dest = File::new(&ci_shared.filepath);
        let old_dest = File::new(&ci_old.filepath);

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 2);

        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-new".into(),
                activity: DplActivity::Deployed,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );

        assert_eq!(
            ComparableOutcome::from(&outcomes[1]),
            ComparableOutcome {
                id: "dpl-old".into(),
                activity: DplActivity::Archived,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );

        assert!(
            shared_dest.path().exists(),
            "shared file should be protected from deletion"
        );
        assert!(!old_dest.path().exists(), "old-only file should be deleted");
    }

    #[tokio::test]
    async fn already_removing_transitions_to_archived() {
        let fixture = Fixture::new().await;

        let cfg_inst = make_cfg_inst(fixture.fixture_path("removing.json"));
        fixture
            .seed_cfg_inst(&cfg_inst, r#"{"removing": true}"#.into())
            .await;

        fixture.deploy("dpl-removing", &[&cfg_inst]).await;

        let dpl = Deployment {
            id: "dpl-removing".to_string(),
            target_status: DplTarget::Archived,
            activity_status: DplActivity::Removing,
            config_instance_ids: vec![cfg_inst.id.clone()],
            ..Default::default()
        };
        fixture.seed_deployment(&dpl).await;

        let dest = File::new(&cfg_inst.filepath);
        assert!(dest.path().exists(), "file should exist before removal");

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-removing".into(),
                activity: DplActivity::Archived,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );
        assert!(
            !dest.path().exists(),
            "file should be deleted after removal"
        );
    }

    #[tokio::test]
    async fn remove_io_error_permission_denied() {
        let fixture = Fixture::new().await;

        let cfg_inst = make_cfg_inst(fixture.fixture_path("remove-locked/config.json"));
        fixture
            .seed_cfg_inst(&cfg_inst, r#"{"locked": true}"#.into())
            .await;

        fixture.deploy("dpl-remove-locked", &[&cfg_inst]).await;

        let dest = File::new(&cfg_inst.filepath);
        assert!(
            dest.path().exists(),
            "file should exist after initial deploy"
        );

        let parent_dir = dest.parent().unwrap();
        let _read_only = make_read_only(&parent_dir);

        fixture
            .seed_for_removal("dpl-remove-locked", &[&cfg_inst])
            .await;

        let outcomes = fixture.apply().await.unwrap();

        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-remove-locked".into(),
                activity: DplActivity::Removing,
                error_status: DplErrStatus::Retrying,
                attempts: 1,
                has_error: true,
                has_wait: true,
                in_cooldown: true,
                transitioned: true,
            }
        );

        assert!(
            dest.path().exists(),
            "file should still exist after permission-denied removal"
        );
    }
}

mod archive_action {
    use super::*;

    #[tokio::test]
    async fn staged_target_queued_activity() {
        let fixture = Fixture::new().await;

        let dpl = make_deployment(
            "dpl-archive-1",
            DplTarget::Staged,
            DplActivity::Queued,
            vec![],
        );
        fixture.seed_deployment(&dpl).await;

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-archive-1".into(),
                activity: DplActivity::Archived,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );
    }

    #[tokio::test]
    async fn archived_target_queued_activity() {
        let fixture = Fixture::new().await;

        let dpl = make_deployment(
            "dpl-archive-2",
            DplTarget::Archived,
            DplActivity::Queued,
            vec![],
        );
        fixture.seed_deployment(&dpl).await;

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-archive-2".into(),
                activity: DplActivity::Archived,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );
    }

    #[tokio::test]
    async fn archived_target_drifted_activity() {
        let fixture = Fixture::new().await;

        let dpl = make_deployment(
            "dpl-archive-3",
            DplTarget::Archived,
            DplActivity::Drifted,
            vec![],
        );
        fixture.seed_deployment(&dpl).await;

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-archive-3".into(),
                activity: DplActivity::Archived,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );
    }

    #[tokio::test]
    async fn archived_target_staged_activity() {
        let fixture = Fixture::new().await;

        let dpl = make_deployment(
            "dpl-archive-4",
            DplTarget::Archived,
            DplActivity::Staged,
            vec![],
        );
        fixture.seed_deployment(&dpl).await;

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-archive-4".into(),
                activity: DplActivity::Archived,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );
    }
}

mod no_action {
    use super::*;

    #[tokio::test]
    async fn non_actionable_deployments_skipped() {
        let fixture = Fixture::new().await;

        let deployment1 =
            make_deployment("dpl-noop-1", DplTarget::Staged, DplActivity::Staged, vec![]);
        let deployment2 =
            make_deployment("dpl-noop-2", DplTarget::Staged, DplActivity::Staged, vec![]);
        fixture.seed_deployment(&deployment1).await;
        fixture.seed_deployment(&deployment2).await;

        let outcomes = fixture.apply().await.unwrap();
        assert!(outcomes.is_empty());
    }

    #[tokio::test]
    async fn steady_state_deployed_is_noop() {
        let fixture = Fixture::new().await;

        let cfg_inst = make_cfg_inst(fixture.fixture_path("already-deployed.json"));
        fixture.seed_cfg_inst(&cfg_inst, "content".into()).await;

        let dpl = make_deployment(
            "dpl-steady",
            DplTarget::Deployed,
            DplActivity::Deployed,
            vec![cfg_inst.id.clone()],
        );
        fixture.seed_deployment(&dpl).await;

        let outcomes = fixture.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-steady".into(),
                activity: DplActivity::Deployed,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: false,
            }
        );
    }
}

mod wait_action {
    use super::*;

    #[tokio::test]
    async fn target_deployed_in_cooldown() {
        let f = Fixture::new().await;

        let mut dpl = make_deployment("dpl-wait", DplTarget::Deployed, DplActivity::Queued, vec![]);
        dpl.set_cooldown(TimeDelta::minutes(60));
        f.seed_deployment(&dpl).await;

        let outcomes = f.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-wait".into(),
                activity: DplActivity::Queued,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: true,
                in_cooldown: true,
                transitioned: false,
            }
        );
        let wait = outcomes[0].wait.unwrap();
        assert!(
            wait.num_seconds() > 3500,
            "wait should be ~60 min, got {}s",
            wait.num_seconds()
        );
    }

    #[tokio::test]
    async fn actionable_in_cooldown() {
        let f = Fixture::new().await;

        let mut dpl = make_deployment(
            "dpl-wait-act",
            DplTarget::Archived,
            DplActivity::Deployed,
            vec![],
        );
        dpl.set_cooldown(TimeDelta::minutes(60));
        f.seed_deployment(&dpl).await;

        let outcomes = f.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-wait-act".into(),
                activity: DplActivity::Deployed,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: true,
                in_cooldown: true,
                transitioned: false,
            }
        );
        let wait = outcomes[0].wait.unwrap();
        assert!(wait.num_seconds() > 3500);
    }
}

mod ordering_and_composition {
    use super::*;

    #[tokio::test]
    async fn deployed_target_first_then_actionables() {
        let f = Fixture::new().await;

        let ci = make_cfg_inst(f.fixture_path("active.json"));
        f.seed_cfg_inst(&ci, "active-content".into()).await;

        let dpl_active = make_deployment(
            "dpl-active",
            DplTarget::Deployed,
            DplActivity::Queued,
            vec![ci.id.clone()],
        );
        let dpl_stale = make_deployment(
            "dpl-stale",
            DplTarget::Archived,
            DplActivity::Deployed,
            vec![],
        );
        f.seed_deployment(&dpl_active).await;
        f.seed_deployment(&dpl_stale).await;

        let outcomes = f.apply().await.unwrap();
        assert_eq!(outcomes.len(), 2);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-active".into(),
                activity: DplActivity::Deployed,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            },
            "the deployed target should come first"
        );
        assert_eq!(
            ComparableOutcome::from(&outcomes[1]),
            ComparableOutcome {
                id: "dpl-stale".into(),
                activity: DplActivity::Archived,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );
    }

    #[tokio::test]
    async fn stale_removed_alongside_active() {
        let f = Fixture::new().await;

        let ci = make_cfg_inst(f.fixture_path("active.json"));
        f.seed_cfg_inst(&ci, "active-content".into()).await;

        f.seed_for_deploy("active", &[&ci]).await;
        f.seed_for_removal("stale-1", &[]).await;
        f.seed_for_removal("stale-2", &[]).await;

        let outcomes = f.apply().await.unwrap();
        assert_eq!(outcomes.len(), 3);

        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "active".into(),
                activity: DplActivity::Deployed,
                error_status: DplErrStatus::None,
                attempts: 0,
                has_error: false,
                has_wait: false,
                in_cooldown: false,
                transitioned: true,
            }
        );

        let stale_expected = ComparableOutcome {
            id: String::new(),
            activity: DplActivity::Archived,
            error_status: DplErrStatus::None,
            attempts: 0,
            has_error: false,
            has_wait: false,
            in_cooldown: false,
            transitioned: true,
        };
        let stale_outcomes: Vec<_> = outcomes
            .iter()
            .filter(|o| o.deployment.id.starts_with("stale"))
            .collect();
        assert_eq!(stale_outcomes.len(), 2);
        for o in stale_outcomes {
            let mut actual = ComparableOutcome::from(o);
            actual.id = String::new();
            assert_eq!(actual, stale_expected);
        }
    }
}

mod file_rule_validation {
    use super::*;

    async fn seed_replacement(f: &Fixture, release_id: &str) -> (File, File) {
        let ci_old = make_cfg_inst(f.fixture_path("old-config.json"));
        f.seed_cfg_inst(&ci_old, r#"{"old": true}"#.into()).await;
        f.seed_deployment(&make_deployment(
            "dpl-old",
            DplTarget::Deployed,
            DplActivity::Queued,
            vec![ci_old.id.clone()],
        ))
        .await;
        f.apply().await.unwrap();
        f.seed_deployment(&make_deployment(
            "dpl-old",
            DplTarget::Archived,
            DplActivity::Deployed,
            vec![ci_old.id.clone()],
        ))
        .await;

        let ci_new = make_cfg_inst(f.fixture_path("new-config.json"));
        f.seed_cfg_inst(&ci_new, r#"{"new": true}"#.into()).await;
        let mut dpl = make_deployment(
            "dpl-new",
            DplTarget::Deployed,
            DplActivity::Queued,
            vec![ci_new.id.clone()],
        );
        dpl.release_id = release_id.to_string();
        f.seed_deployment(&dpl).await;

        (File::new(&ci_new.filepath), File::new(&ci_old.filepath))
    }

    async fn assert_rejected(f: &Fixture, new_file: &File, old_file: &File) {
        let outcomes = f.apply().await.unwrap();

        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            ComparableOutcome::from(&outcomes[0]),
            ComparableOutcome {
                id: "dpl-new".into(),
                activity: DplActivity::Queued,
                error_status: DplErrStatus::Retrying,
                attempts: 1,
                has_error: true,
                has_wait: true,
                in_cooldown: true,
                transitioned: true,
            }
        );
        assert!(matches!(
            outcomes[0].error,
            Some(DeployErr::InvalidFileRules(_))
        ));
        assert!(!new_file.exists(), "rejected config should not be written");
        assert!(old_file.exists(), "old config should survive the rejection");
    }

    #[tokio::test]
    async fn invalid_glob_rejects_deployment() {
        let f = Fixture::new().await;
        f.seed_release(
            "rls-bad",
            &[
                make_file_rule("fr-ok", "/logs/*.log"),
                make_file_rule("fr-bad", "/logs/[ab.log"),
            ],
        )
        .await;
        let (new_file, old_file) = seed_replacement(&f, "rls-bad").await;
        assert_rejected(&f, &new_file, &old_file).await;
    }

    #[tokio::test]
    async fn duplicate_rule_id_rejects_deployment() {
        let f = Fixture::new().await;
        let rule = make_file_rule("fr-1", "/logs/*.log");
        f.seed_release("rls-dup", &[rule.clone(), rule]).await;
        let (new_file, old_file) = seed_replacement(&f, "rls-dup").await;
        assert_rejected(&f, &new_file, &old_file).await;
    }

    #[tokio::test]
    async fn missing_release_blocks_deployment() {
        let f = Fixture::new().await;
        let ci = make_cfg_inst(f.fixture_path("config.json"));
        f.seed_cfg_inst(&ci, r#"{"a": 1}"#.into()).await;
        let dpl = make_deployment(
            "dpl-1",
            DplTarget::Deployed,
            DplActivity::Queued,
            vec![ci.id.clone()],
        );
        // lint:allow(funccomment) — a sync would also have stored the deployment's release
        f.deployments
            .write(dpl.id.clone(), dpl, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();

        let outcomes = f.apply().await.unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(outcomes[0].deployment.error_status, DplErrStatus::Retrying);
        assert!(matches!(outcomes[0].error, Some(DeployErr::DiskErr(_))));
        assert!(!File::new(&ci.filepath).exists());
    }

    #[tokio::test]
    async fn valid_rules_deploy() {
        let f = Fixture::new().await;
        f.seed_release("rls-ok", &[make_file_rule("fr-ok", "/logs/**/*.log")])
            .await;
        let (new_file, old_file) = seed_replacement(&f, "rls-ok").await;

        let outcomes = f.apply().await.unwrap();
        assert!(outcomes.iter().all(|o| o.error.is_none()));
        assert_eq!(
            outcomes[0].deployment.activity_status,
            DplActivity::Deployed
        );
        assert!(new_file.exists(), "valid release config should be written");
        assert!(!old_file.exists(), "old config should be removed");
    }
}
