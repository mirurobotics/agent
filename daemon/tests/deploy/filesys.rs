// standard crates
use std::path::{Path, PathBuf};

// internal crates
use crate::test_utils::filesys::{dirs as test_dirs, files as test_files};
use miru_daemon::deploy::filesys::{deploy, remove, BACKUP_FILE_PREFIX};
use miru_daemon::deploy::DeployErr;
use miru_daemon::disk;
use miru_daemon::filesys::{self, dirs, files, Overwrite, PathExt, WriteOptions};
use miru_daemon::models::{ConfigInstance, Deployment, DplActivity, DplTarget};

// external crates
use serde_json::json;

struct Fixture {
    cfg_inst_index: disk::CfgInsts,
    cfg_inst_content: disk::CfgInstContent,
    pub(super) temp_dir: test_dirs::TempDir,
}

impl Fixture {
    async fn new() -> Self {
        let temp_dir = test_dirs::temp("deploy-filesys-test").unwrap();
        let resources_dir = temp_dir.subdir("resources");

        let (cfg_inst_index, _) =
            disk::CfgInsts::spawn(16, resources_dir.file("ci_index.json"), 1000)
                .await
                .unwrap();
        let (cfg_inst_content, _) =
            disk::CfgInstContent::spawn(16, resources_dir.subdir("content"), 1000)
                .await
                .unwrap();

        Self {
            cfg_inst_index,
            cfg_inst_content,
            temp_dir,
        }
    }

    async fn fixture_path(&self, rel: &str) -> String {
        self.temp_dir.path().join(rel).display().to_string()
    }

    async fn seed_cfg_inst(&self, cfg_inst: &ConfigInstance, content: String) {
        self.cfg_inst_index
            .write(
                cfg_inst.id.clone(),
                cfg_inst.clone(),
                |_, _| false,
                Overwrite::Allow,
            )
            .await
            .unwrap();
        self.cfg_inst_content
            .write(
                cfg_inst.id.clone(),
                content.clone(),
                |_, _| false,
                Overwrite::Allow,
            )
            .await
            .unwrap();
    }

    async fn seed_new_cfg_inst(&self, filepath: &str, content: &str) -> ConfigInstance {
        let cfg_inst = ConfigInstance {
            filepath: filepath.to_string(),
            ..Default::default()
        };
        self.seed_cfg_inst(&cfg_inst, content.to_string()).await;
        cfg_inst
    }

    fn new_queued(&self, cfg_insts: &[ConfigInstance]) -> Deployment {
        Deployment {
            target_status: DplTarget::Deployed,
            activity_status: DplActivity::Queued,
            config_instance_ids: cfg_insts
                .iter()
                .map(|cfg_inst| cfg_inst.id.clone())
                .collect(),
            ..Default::default()
        }
    }

    fn new_staged(&self, cfg_insts: &[ConfigInstance]) -> Deployment {
        Deployment {
            target_status: DplTarget::Staged,
            activity_status: DplActivity::Staged,
            config_instance_ids: cfg_insts
                .iter()
                .map(|cfg_inst| cfg_inst.id.clone())
                .collect(),
            ..Default::default()
        }
    }

    fn new_removing(&self, cfg_insts: &[ConfigInstance]) -> Deployment {
        Deployment {
            target_status: DplTarget::Archived,
            activity_status: DplActivity::Removing,
            config_instance_ids: cfg_insts
                .iter()
                .map(|cfg_inst| cfg_inst.id.clone())
                .collect(),
            ..Default::default()
        }
    }

    fn storage_ref(&self) -> disk::CfgInstRef<'_> {
        disk::CfgInstRef {
            index: &self.cfg_inst_index,
            content: &self.cfg_inst_content,
        }
    }

    async fn deploy(&self, deployment: &Deployment) -> Result<(), DeployErr> {
        deploy(&self.storage_ref(), deployment).await
    }

    async fn remove(
        &self,
        deployment: &Deployment,
        keeps: &[filesys::File],
    ) -> Result<(), DeployErr> {
        remove(&self.storage_ref(), deployment, keeps).await
    }
}

async fn assert_no_backup_files(dir: &filesys::Dir) {
    let leftover = detect_backup_files(dir).await;
    assert!(
        leftover.is_empty(),
        "expected no miru.backup.* siblings, found {leftover:?}"
    );
}

async fn detect_backup_files(dir: &filesys::Dir) -> Vec<filesys::File> {
    dirs::files(dir)
        .await
        .unwrap()
        .into_iter()
        .filter(|file| {
            file.name()
                .map(|name| name.starts_with(BACKUP_FILE_PREFIX))
                .unwrap_or(false)
        })
        .collect()
}

pub mod deploy_func_success {
    use super::*;

    #[tokio::test]
    async fn creates_new_file() {
        let fixture = Fixture::new().await;
        let filepath = fixture.fixture_path("test/filepath.json").await;
        let cfg_inst = ConfigInstance {
            filepath: filepath.clone(),
            ..Default::default()
        };
        let content = "{\"speed\": 4}".to_string();
        fixture.seed_cfg_inst(&cfg_inst, content.clone()).await;

        let deployment = fixture.new_queued(std::slice::from_ref(&cfg_inst));
        fixture.deploy(&deployment).await.unwrap();

        let actual = files::read_string(&filesys::File::new(&filepath))
            .await
            .unwrap();
        assert_eq!(actual, content);
    }

    #[tokio::test]
    async fn overwrites_existing_file() {
        let fixture = Fixture::new().await;
        let filepath = fixture.fixture_path("test/filepath").await;
        let cfg_inst = ConfigInstance {
            filepath: filepath.clone(),
            ..Default::default()
        };
        let new_content = "{\"speed\": 4}".to_string();
        fixture.seed_cfg_inst(&cfg_inst, new_content.clone()).await;

        let file = filesys::File::new(&filepath);
        files::write_json(&file, &json!({"old": true}), WriteOptions::OVERWRITE_ATOMIC)
            .await
            .unwrap();

        let deployment = fixture.new_queued(std::slice::from_ref(&cfg_inst));
        fixture.deploy(&deployment).await.unwrap();

        let actual = files::read_string(&filesys::File::new(&filepath))
            .await
            .unwrap();
        assert_eq!(actual, new_content);
    }

    #[tokio::test]
    async fn multiple_config_instances() {
        let fixture = Fixture::new().await;
        let mut cfg_insts = Vec::new();
        let mut contents = Vec::new();
        for i in 0..3 {
            let filepath = fixture.fixture_path(&format!("test/filepath{i}")).await;
            let cfg_inst = ConfigInstance {
                filepath,
                ..Default::default()
            };
            let content = format!("{{\"index\": {i}}}");
            fixture.seed_cfg_inst(&cfg_inst, content.clone()).await;
            cfg_insts.push(cfg_inst);
            contents.push(content);
        }

        let deployment = fixture.new_queued(&cfg_insts);
        fixture.deploy(&deployment).await.unwrap();

        for (i, cfg_inst) in cfg_insts.iter().enumerate() {
            let actual = files::read_string(&filesys::File::new(&cfg_inst.filepath))
                .await
                .unwrap();
            assert_eq!(actual, contents[i]);
        }
    }

    #[tokio::test]
    async fn backup_files_not_leaked() {
        let fixture = Fixture::new().await;

        let a_path = fixture.temp_dir.path().join("a.json").display().to_string();
        let b_path = fixture.temp_dir.path().join("b.json").display().to_string();
        let a_cfg = ConfigInstance {
            filepath: a_path.clone(),
            ..Default::default()
        };
        let b_cfg = ConfigInstance {
            filepath: b_path.clone(),
            ..Default::default()
        };
        fixture.seed_cfg_inst(&a_cfg, "new_a".to_string()).await;
        fixture.seed_cfg_inst(&b_cfg, "new_b".to_string()).await;

        let deployment = fixture.new_queued(&[a_cfg, b_cfg]);
        fixture.deploy(&deployment).await.unwrap();

        let a_actual = files::read_string(&filesys::File::new(&a_path))
            .await
            .unwrap();
        assert_eq!(a_actual, "new_a");
        let b_actual = files::read_string(&filesys::File::new(&b_path))
            .await
            .unwrap();
        assert_eq!(b_actual, "new_b");

        assert_no_backup_files(fixture.temp_dir.dir()).await;
    }

    #[tokio::test]
    async fn deploy_is_idempotent() {
        let fixture = Fixture::new().await;
        let filepath = fixture.fixture_path("test/filepath").await;
        let cfg_inst = ConfigInstance {
            filepath: filepath.clone(),
            ..Default::default()
        };
        let content = "{\"speed\": 4}".to_string();
        fixture.seed_cfg_inst(&cfg_inst, content.clone()).await;

        let deployment = fixture.new_queued(std::slice::from_ref(&cfg_inst));

        fixture.deploy(&deployment).await.unwrap();
        fixture.deploy(&deployment).await.unwrap();

        let actual = files::read_string(&filesys::File::new(&filepath))
            .await
            .unwrap();
        assert_eq!(actual, content);
    }

    #[tokio::test]
    async fn nested_filepath() {
        let fixture = Fixture::new().await;
        let filepath = fixture.fixture_path("deeply/nested/path/config.json").await;
        let cfg_inst = ConfigInstance {
            filepath: filepath.clone(),
            ..Default::default()
        };
        let content = "{\"nested\": true}".to_string();
        fixture.seed_cfg_inst(&cfg_inst, content.clone()).await;

        let deployment = fixture.new_queued(std::slice::from_ref(&cfg_inst));
        fixture.deploy(&deployment).await.unwrap();

        let actual = files::read_string(&filesys::File::new(&filepath))
            .await
            .unwrap();
        assert_eq!(actual, content);
    }

    #[tokio::test]
    async fn write_files_creates_parent_directories() {
        let fixture = Fixture::new().await;
        let filepath = fixture.fixture_path("a/b/c/config.json").await;
        let cfg_inst = ConfigInstance {
            filepath: filepath.clone(),
            ..Default::default()
        };
        let content = "{\"nested\": true}".to_string();
        fixture.seed_cfg_inst(&cfg_inst, content.clone()).await;

        assert!(!fixture.temp_dir.path().join("a").exists());

        let deployment = fixture.new_queued(std::slice::from_ref(&cfg_inst));
        fixture.deploy(&deployment).await.unwrap();

        let actual = files::read_string(&filesys::File::new(&filepath))
            .await
            .unwrap();
        assert_eq!(actual, content);
    }

    #[tokio::test]
    async fn stale_backup_overwritten() {
        let fixture = Fixture::new().await;

        let a_path = fixture.temp_dir.path().join("a.json").display().to_string();
        test_files::seed(&filesys::File::new(&a_path), "old_a").await;

        let stale_backup = fixture.temp_dir.path().join("miru.backup.a.json");
        test_files::seed(&filesys::File::new(&stale_backup), "stale_backup").await;
        assert!(stale_backup.exists());

        let a_cfg = ConfigInstance {
            filepath: a_path.clone(),
            ..Default::default()
        };
        fixture.seed_cfg_inst(&a_cfg, "new_a".to_string()).await;

        let deployment = fixture.new_queued(std::slice::from_ref(&a_cfg));
        fixture.deploy(&deployment).await.unwrap();

        let actual = files::read_string(&filesys::File::new(&a_path))
            .await
            .unwrap();
        assert_eq!(actual, "new_a");

        let leftover = detect_backup_files(fixture.temp_dir.dir()).await;
        assert!(
            leftover.is_empty(),
            "expected stale backup to be cleaned up, found {leftover:?}"
        );
    }
}

pub mod deploy_func_validation_errs {
    use super::*;
    use miru_daemon::filesys::PathExt;

    #[tokio::test]
    async fn wrong_target_status_returns_error() {
        let fixture = Fixture::new().await;
        let cfg_inst = ConfigInstance {
            filepath: fixture.fixture_path("test/filepath").await,
            ..Default::default()
        };
        fixture
            .seed_cfg_inst(&cfg_inst, "{\"ok\": true}".to_string())
            .await;

        let deployment = fixture.new_staged(std::slice::from_ref(&cfg_inst));

        let result = fixture.deploy(&deployment).await;
        match result {
            Err(DeployErr::InvalidDeploymentTarget(err)) => {
                assert_eq!(err.deployment_id, deployment.id);
                assert_eq!(err.target_status, DplTarget::Staged);
            }
            _ => panic!("expected InvalidDeploymentTarget error"),
        }
    }

    #[tokio::test]
    async fn empty_config_instance_ids_returns_error() {
        let fixture = Fixture::new().await;
        let deployment = fixture.new_queued(&[]);

        let result = fixture.deploy(&deployment).await;
        assert!(matches!(result, Err(DeployErr::EmptyConfigInstances(_))));
    }

    #[tokio::test]
    async fn missing_config_instance_returns_error() {
        let fixture = Fixture::new().await;
        let deployment = Deployment {
            target_status: DplTarget::Deployed,
            config_instance_ids: vec!["nonexistent-id".to_string()],
            ..Default::default()
        };
        let result = fixture.deploy(&deployment).await;
        assert!(
            matches!(result, Err(DeployErr::CacheErr(_))),
            "expected CacheErr for missing config instance, got {result:?}"
        );
    }

    #[tokio::test]
    async fn missing_content_returns_error() {
        let fixture = Fixture::new().await;
        let cfg_inst = ConfigInstance {
            filepath: fixture.fixture_path("test/filepath").await,
            ..Default::default()
        };
        fixture
            .cfg_inst_index
            .write(
                cfg_inst.id.clone(),
                cfg_inst.clone(),
                |_, _| false,
                Overwrite::Allow,
            )
            .await
            .unwrap();

        let deployment = fixture.new_queued(&[cfg_inst]);
        let result = fixture.deploy(&deployment).await;
        assert!(
            matches!(result, Err(DeployErr::CacheErr(_))),
            "expected CacheErr for missing config content, got {result:?}"
        );
    }

    #[tokio::test]
    async fn duplicate_cfg_inst_filepaths() {
        let fixture = Fixture::new().await;

        let filepath = fixture
            .temp_dir
            .path()
            .join("config.json")
            .display()
            .to_string();

        let cfg_inst_1 = ConfigInstance {
            filepath: filepath.clone(),
            ..Default::default()
        };
        let cfg_inst_2 = ConfigInstance {
            filepath: filepath.clone(),
            ..Default::default()
        };
        fixture
            .seed_cfg_inst(&cfg_inst_1, "content_1".to_string())
            .await;
        fixture
            .seed_cfg_inst(&cfg_inst_2, "content_2".to_string())
            .await;

        let deployment = fixture.new_queued(&[cfg_inst_1, cfg_inst_2]);
        let result = fixture.deploy(&deployment).await;

        assert!(
            matches!(result, Err(DeployErr::DuplicateFilepath(_))),
            "expected DuplicateFilepath error, got {result:?}"
        );
    }

    #[tokio::test]
    async fn duplicate_cfg_inst_filepaths_after_normalization() {
        let fixture = Fixture::new().await;

        let base = fixture.temp_dir.path().display().to_string();
        let raw_a = format!("{base}/./config.json");
        let raw_b = format!("{base}/config.json");
        assert_ne!(raw_a, raw_b, "raw strings must differ for this test");

        let cfg_inst_1 = ConfigInstance {
            filepath: raw_a,
            ..Default::default()
        };
        let cfg_inst_2 = ConfigInstance {
            filepath: raw_b,
            ..Default::default()
        };
        fixture
            .seed_cfg_inst(&cfg_inst_1, "content_1".to_string())
            .await;
        fixture
            .seed_cfg_inst(&cfg_inst_2, "content_2".to_string())
            .await;

        let deployment = fixture.new_queued(&[cfg_inst_1, cfg_inst_2]);
        let result = fixture.deploy(&deployment).await;

        assert!(
            matches!(result, Err(DeployErr::DuplicateFilepath(_))),
            "expected DuplicateFilepath error for normalized-duplicate paths, got {result:?}"
        );
    }

    #[tokio::test]
    async fn relative_filepath_rejected() {
        let fixture = Fixture::new().await;
        let cfg_inst = ConfigInstance {
            filepath: "relative/config.json".to_string(),
            ..Default::default()
        };
        let content = "{\"relative\": true}".to_string();
        fixture.seed_cfg_inst(&cfg_inst, content).await;

        let deployment = fixture.new_queued(std::slice::from_ref(&cfg_inst));
        let result = fixture.deploy(&deployment).await;

        assert!(
            matches!(result, Err(DeployErr::PathNotAllowed(_))),
            "expected PathNotAllowed, got {result:?}"
        );

        assert!(
            !filesys::File::new(Path::new("relative").join("config.json")).exists(),
            "relative path file should not exist",
        );
    }

    #[tokio::test]
    async fn rejects_parent_traversal_filepath() {
        let fixture = Fixture::new().await;
        // lint:allow(funccomment) — rooted in the temp dir so it can't hit a system file
        let base = fixture.temp_dir.path().display().to_string();
        let traversal_path = format!("{base}/myapp/../passwd");
        let cfg_inst = ConfigInstance {
            filepath: traversal_path.clone(),
            ..Default::default()
        };
        fixture
            .seed_cfg_inst(&cfg_inst, "{\"traversal\": true}".to_string())
            .await;

        let deployment = fixture.new_queued(std::slice::from_ref(&cfg_inst));
        let result = fixture.deploy(&deployment).await;

        assert!(
            matches!(result, Err(DeployErr::PathNotAllowed(_))),
            "expected PathNotAllowed, got {result:?}"
        );

        assert!(
            !filesys::File::new(Path::new(&traversal_path)).exists(),
            "parent traversal path file should not exist",
        );
    }

    #[tokio::test]
    async fn rejects_invalid_filepath_after_valid_one() {
        let fixture = Fixture::new().await;

        let good_path = fixture.fixture_path("good.json").await;
        let good_cfg = ConfigInstance {
            filepath: good_path.clone(),
            ..Default::default()
        };
        let bad_cfg = ConfigInstance {
            filepath: "relative/config.json".to_string(),
            ..Default::default()
        };
        fixture
            .seed_cfg_inst(&good_cfg, "good content".to_string())
            .await;
        fixture
            .seed_cfg_inst(&bad_cfg, "bad content".to_string())
            .await;

        let deployment = fixture.new_queued(&[good_cfg.clone(), bad_cfg.clone()]);
        let result = fixture.deploy(&deployment).await;
        assert!(
            matches!(result, Err(DeployErr::PathNotAllowed(_))),
            "expected PathNotAllowed, got {result:?}"
        );

        assert!(
            !filesys::File::new(&good_path).exists(),
            "good.json should not exist — validate_cfg_insts must reject the deployment before any writes"
        );
        assert!(
            !filesys::File::new(PathBuf::from("relative").join("config.json")).exists(),
            "relative path must not be created"
        );
    }
}

pub mod deploy_func_backup_errs {
    use super::*;

    async fn create_subdir(fixture: &Fixture, name: &str) -> (filesys::Dir, String) {
        let dir = fixture.temp_dir.subdir(name);
        dirs::create(&dir).await.unwrap();
        let path = dir.path().display().to_string();
        (dir, path)
    }

    // Windows reports `PermissionDenied` for this open, so the error differs by platform.
    #[cfg(unix)]
    fn is_backup_copy_failure(result: &Result<(), DeployErr>) -> bool {
        matches!(result, Err(DeployErr::FileSysErr(_)))
    }

    #[cfg(windows)]
    fn is_backup_copy_failure(result: &Result<(), DeployErr>) -> bool {
        matches!(result, Err(DeployErr::BackupAccessDenied(_)))
    }

    #[tokio::test]
    async fn directory_destination_fails_the_backup_copy() {
        let fixture = Fixture::new().await;
        let (dest_dir, c_path) = create_subdir(&fixture, "c.json").await;

        let c_cfg = ConfigInstance {
            filepath: c_path.clone(),
            ..Default::default()
        };
        fixture.seed_cfg_inst(&c_cfg, "new".to_string()).await;

        let deployment = fixture.new_queued(std::slice::from_ref(&c_cfg));
        let result = fixture.deploy(&deployment).await;
        assert!(
            is_backup_copy_failure(&result),
            "expected a backup copy failure, got {result:?}"
        );

        assert!(
            dest_dir.path().is_dir(),
            "destination directory must be left in place"
        );
        assert_no_backup_files(fixture.temp_dir.dir()).await;
    }

    #[tokio::test]
    async fn copy_backups_failure_retains_original_files() {
        let fixture = Fixture::new().await;

        let a_path = fixture.temp_dir.path().join("a.json").display().to_string();
        let b_path = fixture.temp_dir.path().join("b.json").display().to_string();
        test_files::seed(&filesys::File::new(&a_path), "old_a").await;
        test_files::seed(&filesys::File::new(&b_path), "old_b").await;

        let (c_dir, c_path) = create_subdir(&fixture, "c.json").await;

        let a_cfg = fixture.seed_new_cfg_inst(&a_path, "new_a").await;
        let b_cfg = fixture.seed_new_cfg_inst(&b_path, "new_b").await;
        let c_cfg = fixture.seed_new_cfg_inst(&c_path, "new_c").await;

        let deployment = fixture.new_queued(&[a_cfg, b_cfg, c_cfg]);
        let result = fixture.deploy(&deployment).await;
        assert!(
            is_backup_copy_failure(&result),
            "expected a backup copy failure, got {result:?}"
        );

        let a_actual = files::read_string(&filesys::File::new(&a_path))
            .await
            .unwrap();
        assert_eq!(a_actual, "old_a");
        let b_actual = files::read_string(&filesys::File::new(&b_path))
            .await
            .unwrap();
        assert_eq!(b_actual, "old_b");
        assert!(
            c_dir.path().is_dir(),
            "directory destination must be left in place"
        );

        assert_no_backup_files(fixture.temp_dir.dir()).await;
    }
}

pub mod deploy_func_write_errs {
    use super::*;
    use miru_daemon::filesys::PathExt;

    async fn create_parent_as_file(fixture: &Fixture, parent: &str, name: &str) -> String {
        let blocker = fixture.temp_dir.file(parent);
        test_files::seed(&blocker, "not-a-dir").await;
        blocker.path().join(name).display().to_string()
    }

    #[tokio::test]
    async fn write_fails_when_parent_is_a_file() {
        let fixture = Fixture::new().await;
        let filepath = create_parent_as_file(&fixture, "locked", "config.json").await;
        let cfg_inst = ConfigInstance {
            filepath: filepath.clone(),
            ..Default::default()
        };
        fixture
            .seed_cfg_inst(&cfg_inst, "{\"locked\": true}".to_string())
            .await;

        let deployment = fixture.new_queued(std::slice::from_ref(&cfg_inst));
        let result = fixture.deploy(&deployment).await;
        assert!(
            matches!(result, Err(DeployErr::FileSysErr(_))),
            "expected FileSysErr, got {result:?}"
        );

        assert!(
            !filesys::File::new(&filepath).exists(),
            "file should not exist under a file parent"
        );

        assert_no_backup_files(fixture.temp_dir.dir()).await;
    }

    #[tokio::test]
    async fn write_files_restores_existing_files_on_mid_failure() {
        let fixture = Fixture::new().await;

        let a_path = fixture.temp_dir.file("a.json").path().display().to_string();
        let b_path = fixture.temp_dir.file("b.json").path().display().to_string();
        test_files::seed(&filesys::File::new(&a_path), "old_a").await;
        test_files::seed(&filesys::File::new(&b_path), "old_b").await;

        let c_path = create_parent_as_file(&fixture, "locked", "c.json").await;

        let a_cfg = fixture.seed_new_cfg_inst(&a_path, "new_a").await;
        let b_cfg = fixture.seed_new_cfg_inst(&b_path, "new_b").await;
        let c_cfg = fixture.seed_new_cfg_inst(&c_path, "new_c").await;

        let deployment = fixture.new_queued(&[a_cfg, b_cfg, c_cfg]);
        let result = fixture.deploy(&deployment).await;
        assert!(
            matches!(result, Err(DeployErr::FileSysErr(_))),
            "expected FileSysErr, got {result:?}"
        );

        let a_actual = files::read_string(&filesys::File::new(&a_path))
            .await
            .unwrap();
        assert_eq!(a_actual, "old_a");
        let b_actual = files::read_string(&filesys::File::new(&b_path))
            .await
            .unwrap();
        assert_eq!(b_actual, "old_b");

        assert!(
            !filesys::File::new(&c_path).exists(),
            "c.json should not exist under a file parent"
        );

        assert_no_backup_files(fixture.temp_dir.dir()).await;
    }

    #[tokio::test]
    async fn write_files_deletes_new_files_on_mid_failure() {
        let fixture = Fixture::new().await;

        let a_path = fixture.temp_dir.file("a.json").path().display().to_string();
        let b_path = fixture.temp_dir.file("b.json").path().display().to_string();
        let c_path = create_parent_as_file(&fixture, "locked", "c.json").await;

        let a_cfg = fixture.seed_new_cfg_inst(&a_path, "new_a").await;
        let b_cfg = fixture.seed_new_cfg_inst(&b_path, "new_b").await;
        let c_cfg = fixture.seed_new_cfg_inst(&c_path, "new_c").await;

        let deployment = fixture.new_queued(&[a_cfg, b_cfg, c_cfg]);
        let result = fixture.deploy(&deployment).await;
        assert!(
            matches!(&result, Err(DeployErr::FileSysErr(_))),
            "expected FileSysErr, got {result:?}"
        );

        assert!(
            !filesys::File::new(&a_path).exists(),
            "a.json should have been removed by DidNotExist rollback"
        );
        assert!(
            !filesys::File::new(&b_path).exists(),
            "b.json should have been removed by DidNotExist rollback"
        );
        assert!(
            !filesys::File::new(&c_path).exists(),
            "c.json should not exist under a file parent"
        );

        assert_no_backup_files(fixture.temp_dir.dir()).await;
    }

    #[tokio::test]
    async fn write_files_rolls_back_mixed_new_and_existing() {
        let fixture = Fixture::new().await;

        let a_path = fixture.temp_dir.file("a.json").path().display().to_string();
        test_files::seed(&filesys::File::new(&a_path), "old_a").await;

        let b_path = fixture.temp_dir.file("b.json").path().display().to_string();
        let c_path = create_parent_as_file(&fixture, "locked", "c.json").await;

        let a_cfg = fixture.seed_new_cfg_inst(&a_path, "new_a").await;
        let b_cfg = fixture.seed_new_cfg_inst(&b_path, "new_b").await;
        let c_cfg = fixture.seed_new_cfg_inst(&c_path, "new_c").await;

        let deployment = fixture.new_queued(&[a_cfg, b_cfg, c_cfg]);
        let result = fixture.deploy(&deployment).await;
        assert!(
            matches!(&result, Err(DeployErr::FileSysErr(_))),
            "expected FileSysErr, got {result:?}"
        );

        assert_eq!(
            files::read_string(&filesys::File::new(&a_path))
                .await
                .unwrap(),
            "old_a"
        );
        assert!(
            !filesys::File::new(&b_path).exists(),
            "b.json should have been removed by DidNotExist rollback"
        );
        assert!(
            !filesys::File::new(&c_path).exists(),
            "c.json should not exist under a file parent"
        );

        assert_no_backup_files(fixture.temp_dir.dir()).await;
    }
}

pub mod remove_func_success {
    use super::*;
    use miru_daemon::filesys::PathExt;

    async fn seed_and_deploy(fixture: &Fixture, rel: &str, content: &str) -> ConfigInstance {
        let filepath = fixture.fixture_path(rel).await;
        let cfg_inst = ConfigInstance {
            filepath,
            ..Default::default()
        };
        fixture.seed_cfg_inst(&cfg_inst, content.to_string()).await;
        let deploy_dpl = fixture.new_queued(std::slice::from_ref(&cfg_inst));
        fixture.deploy(&deploy_dpl).await.unwrap();
        cfg_inst
    }

    #[tokio::test]
    async fn remove_one_file() {
        let fixture = Fixture::new().await;
        let cfg_inst = seed_and_deploy(&fixture, "config.json", r#"{"v": 1}"#).await;
        let dest = filesys::File::new(&cfg_inst.filepath);
        assert!(dest.path().exists(), "file should exist before removal");

        let dpl = fixture.new_removing(std::slice::from_ref(&cfg_inst));
        fixture.remove(&dpl, &[]).await.unwrap();
        assert!(
            !dest.path().exists(),
            "file should be deleted after removal"
        );
    }

    #[tokio::test]
    async fn remove_multiple_files() {
        let fixture = Fixture::new().await;
        let ci_a = seed_and_deploy(&fixture, "a.json", r#"{"a": 1}"#).await;
        let ci_b = seed_and_deploy(&fixture, "nested/b.json", r#"{"b": 2}"#).await;
        let dest_a = filesys::File::new(&ci_a.filepath);
        let dest_b = filesys::File::new(&ci_b.filepath);

        let dpl = fixture.new_removing(&[ci_a, ci_b]);
        fixture.remove(&dpl, &[]).await.unwrap();
        assert!(!dest_a.path().exists(), "a.json should be deleted");
        assert!(!dest_b.path().exists(), "b.json should be deleted");
    }

    #[tokio::test]
    async fn keeps_protected_files() {
        let fixture = Fixture::new().await;
        let ci_keep = seed_and_deploy(&fixture, "keep.json", r#"{"keep": true}"#).await;
        let ci_remove = seed_and_deploy(&fixture, "remove.json", r#"{"remove": true}"#).await;
        let keep_file = filesys::File::new(&ci_keep.filepath);
        let remove_file = filesys::File::new(&ci_remove.filepath);

        let dpl = fixture.new_removing(&[ci_keep, ci_remove]);
        fixture
            .remove(&dpl, std::slice::from_ref(&keep_file))
            .await
            .unwrap();

        assert!(keep_file.path().exists(), "protected file should survive");
        assert!(
            !remove_file.path().exists(),
            "unprotected file should be deleted"
        );
    }

    #[tokio::test]
    async fn idempotent_when_file_missing() {
        let fixture = Fixture::new().await;
        let filepath = fixture.fixture_path("nonexistent.json").await;
        let cfg_inst = ConfigInstance {
            filepath,
            ..Default::default()
        };
        fixture.seed_cfg_inst(&cfg_inst, "{}".to_string()).await;

        let dpl = fixture.new_removing(std::slice::from_ref(&cfg_inst));
        fixture.remove(&dpl, &[]).await.unwrap();
    }

    #[tokio::test]
    async fn empty_config_instance_ids_is_noop() {
        let fixture = Fixture::new().await;
        let dpl = Deployment {
            target_status: DplTarget::Archived,
            activity_status: DplActivity::Removing,
            config_instance_ids: vec![],
            ..Default::default()
        };
        fixture.remove(&dpl, &[]).await.unwrap();
    }

    #[tokio::test]
    async fn delete_error_is_propagated() {
        let fixture = Fixture::new().await;

        // lint:allow(funccomment) — `remove_file` on a directory fails on every platform
        let dest_dir = fixture.temp_dir.subdir("config.json");
        dirs::create(&dest_dir).await.unwrap();
        let dest = filesys::File::new(dest_dir.path().clone());
        let cfg_inst = ConfigInstance {
            filepath: dest.path().display().to_string(),
            ..Default::default()
        };
        fixture
            .seed_cfg_inst(&cfg_inst, r#"{"v": 1}"#.to_string())
            .await;

        let dpl = fixture.new_removing(std::slice::from_ref(&cfg_inst));
        let result = fixture.remove(&dpl, &[]).await;

        assert!(
            matches!(result, Err(DeployErr::FileSysErr(_))),
            "remove should return error when deletion fails, got {result:?}"
        );
        assert!(
            dest.path().is_dir(),
            "directory destination should still exist since delete was blocked"
        );
    }
}

pub mod remove_func_errs {
    use super::*;

    #[tokio::test]
    async fn missing_cfg_inst_returns_error() {
        let fixture = Fixture::new().await;
        let cfg_inst = ConfigInstance {
            id: "nonexistent-ci".to_string(),
            filepath: fixture
                .temp_dir
                .path()
                .join("missing.json")
                .display()
                .to_string(),
            ..Default::default()
        };
        let dpl = fixture.new_removing(std::slice::from_ref(&cfg_inst));
        let result = fixture.remove(&dpl, &[]).await;
        assert!(
            matches!(result, Err(DeployErr::CacheErr(_))),
            "expected CacheErr for a missing index entry, got {result:?}"
        );
    }

    #[tokio::test]
    async fn relative_filepath_rejected() {
        let fixture = Fixture::new().await;
        let cfg_inst = ConfigInstance {
            filepath: "relative/path.json".to_string(),
            ..Default::default()
        };
        fixture.seed_cfg_inst(&cfg_inst, "{}".to_string()).await;

        let dpl = fixture.new_removing(std::slice::from_ref(&cfg_inst));
        let result = fixture.remove(&dpl, &[]).await;
        assert!(
            matches!(result, Err(DeployErr::PathNotAllowed(_))),
            "should reject relative filepath with PathNotAllowed, got {result:?}"
        );
    }

    #[tokio::test]
    async fn rejects_parent_traversal_filepath() {
        let fixture = Fixture::new().await;
        let tmp = test_dirs::temp("deploy-traversal").unwrap();
        let cfg_inst = ConfigInstance {
            filepath: tmp
                .path()
                .join("myapp")
                .join("..")
                .join("passwd")
                .display()
                .to_string(),
            ..Default::default()
        };
        fixture.seed_cfg_inst(&cfg_inst, "{}".to_string()).await;

        let dpl = fixture.new_removing(std::slice::from_ref(&cfg_inst));
        let result = fixture.remove(&dpl, &[]).await;
        assert!(
            matches!(result, Err(DeployErr::PathNotAllowed(_))),
            "expected PathNotAllowed, got {result:?}"
        );
    }

    #[tokio::test]
    async fn rejects_invalid_filepath_after_valid_one() {
        let fixture = Fixture::new().await;

        let good_path = fixture.fixture_path("good.json").await;
        let good_cfg = ConfigInstance {
            filepath: good_path.clone(),
            ..Default::default()
        };
        let bad_cfg = ConfigInstance {
            filepath: "relative/config.json".to_string(),
            ..Default::default()
        };
        fixture
            .seed_cfg_inst(&good_cfg, "good content".to_string())
            .await;
        fixture
            .seed_cfg_inst(&bad_cfg, "bad content".to_string())
            .await;

        test_files::seed(&filesys::File::new(&good_path), "on_disk_before_remove").await;

        let deployment = fixture.new_removing(&[good_cfg, bad_cfg]);
        let result = fixture.remove(&deployment, &[]).await;
        assert!(
            matches!(result, Err(DeployErr::PathNotAllowed(_))),
            "expected PathNotAllowed, got {result:?}"
        );

        assert!(
            filesys::File::new(&good_path).exists(),
            "good.json should still exist — validate_cfg_insts must reject before any deletes"
        );
        assert!(
            !filesys::File::new(PathBuf::from("relative").join("config.json")).exists(),
            "relative path must not be created"
        );
    }
}
