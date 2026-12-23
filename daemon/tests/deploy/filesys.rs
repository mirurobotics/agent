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

    async fn seed_new_cfg_inst(&self, filepath: &str, content: &str) -> ConfigInstance {
        let cfg_inst = ConfigInstance {
            filepath: filepath.to_string(),
            ..Default::default()
        };
        self.seed_cfg_inst(&cfg_inst, content.to_string()).await;
        cfg_inst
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

    fn new_queued(&self, cfg_insts: &[ConfigInstance]) -> Deployment {
        Self::new_deployment(DplTarget::Deployed, DplActivity::Queued, cfg_insts)
    }

    fn new_staged(&self, cfg_insts: &[ConfigInstance]) -> Deployment {
        Self::new_deployment(DplTarget::Staged, DplActivity::Staged, cfg_insts)
    }

    fn new_removing(&self, cfg_insts: &[ConfigInstance]) -> Deployment {
        Self::new_deployment(DplTarget::Archived, DplActivity::Removing, cfg_insts)
    }

    fn new_deployment(
        target_status: DplTarget,
        activity_status: DplActivity,
        cfg_insts: &[ConfigInstance],
    ) -> Deployment {
        Deployment {
            target_status,
            activity_status,
            config_instance_ids: cfg_insts
                .iter()
                .map(|cfg_inst| cfg_inst.id.clone())
                .collect(),
            ..Default::default()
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

    fn storage_ref(&self) -> disk::CfgInstRef<'_> {
        disk::CfgInstRef {
            index: &self.cfg_inst_index,
            content: &self.cfg_inst_content,
        }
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

#[path = "filesys_deploy_func_success.rs"]
pub mod deploy_func_success;

#[path = "filesys_deploy_func_validation_errs.rs"]
pub mod deploy_func_validation_errs;

#[path = "filesys_deploy_func_backup_errs.rs"]
pub mod deploy_func_backup_errs;

#[path = "filesys_deploy_func_write_errs.rs"]
pub mod deploy_func_write_errs;

#[path = "filesys_remove_func_success.rs"]
pub mod remove_func_success;

#[path = "filesys_remove_func_errs.rs"]
pub mod remove_func_errs;
