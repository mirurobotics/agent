// standard crates
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub mod agent_version;
pub mod config_instances;
pub mod deployments;
pub mod device;
pub mod device_api;
pub mod errors;
pub mod file_rules;
pub mod git_commits;
pub mod layout;
pub mod releases;
pub mod settings;
pub mod setup;
pub mod system_metadata;

pub use self::config_instances::{CfgInstContent, CfgInsts};
pub use self::deployments::{Deployments, DplEntry};
pub use self::device::{activation_state, assert_activated, resolve_device_id, Activation, Device};
pub use self::errors::{DeviceNotActivatedErr, DiskErr};
pub use self::file_rules::{
    file_rules_for_deployed, file_rules_for_deployment, DeployedFileRules, FileRules,
};
pub use self::git_commits::GitCommits;
pub use self::layout::Layout;
pub use self::releases::Releases;
pub use self::settings::{Backend, MQTTBroker, Settings, TCPServer};
pub use crate::network::{BackendHost, MqttHost};

use self::device::Device as DeviceStorage;
use self::errors::DiskErr as StorErr;
use self::layout::Layout as StorLayout;
use crate::actor::SpawnedActor;
use crate::filesys::Overwrite;
use crate::models;
use crate::shutdown::record_shutdown;

use tracing::{error, info};

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Capacities {
    pub cfg_insts: usize,
    pub cfg_inst_content: usize,
    pub deployments: usize,
    pub releases: usize,
    pub file_rules: usize,
    pub git_commits: usize,
}

impl Default for Capacities {
    fn default() -> Self {
        Self {
            cfg_insts: 1000,
            cfg_inst_content: 1000,
            deployments: 100,
            releases: 1000,
            file_rules: 1000,
            git_commits: 100,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CfgInstStor {
    pub index: Arc<CfgInsts>,
    pub content: Arc<CfgInstContent>,
}

pub struct CfgInstRef<'a> {
    pub index: &'a CfgInsts,
    pub content: &'a CfgInstContent,
}

impl CfgInstStor {
    pub fn as_ref(&self) -> CfgInstRef<'_> {
        CfgInstRef {
            index: &self.index,
            content: &self.content,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Storage {
    pub device: Arc<DeviceStorage>,
    pub cfg_insts: CfgInstStor,
    pub deployments: Arc<Deployments>,
    pub releases: Arc<Releases>,
    pub file_rules: Arc<FileRules>,
    pub git_commits: Arc<GitCommits>,
}

pub struct SpawnedStorage {
    pub storage: Storage,
    pub workers: Pin<Box<dyn Future<Output = ()> + Send>>,
}

impl Storage {
    pub async fn init(
        layout: &StorLayout,
        capacities: Capacities,
        device_id: String,
    ) -> Result<SpawnedStorage, StorErr> {
        let device_actor = init_device_storage(layout, device_id).await?;
        let cfg_inst_actors = init_cfg_inst_storage(layout, capacities).await?;
        let deployment_actor = init_deployment_storage(layout, capacities).await?;
        let release_actor = Releases::spawn(64, layout.releases(), capacities.releases).await?;
        let file_rule_actor =
            FileRules::spawn(64, layout.file_rules(), capacities.file_rules).await?;
        let git_commit_actor =
            GitCommits::spawn(64, layout.git_commits(), capacities.git_commits).await?;

        let workers = async move {
            let handles = [
                device_actor.worker_task,
                cfg_inst_actors.index.worker_task,
                cfg_inst_actors.content.worker_task,
                deployment_actor.worker_task,
                release_actor.worker_task,
                file_rule_actor.worker_task,
                git_commit_actor.worker_task,
            ];
            futures::future::join_all(handles).await;
        };

        Ok(SpawnedStorage {
            storage: Storage {
                device: Arc::new(device_actor.handle),
                cfg_insts: CfgInstStor {
                    index: Arc::new(cfg_inst_actors.index.handle),
                    content: Arc::new(cfg_inst_actors.content.handle),
                },
                deployments: Arc::new(deployment_actor.handle),
                releases: Arc::new(release_actor.handle),
                file_rules: Arc::new(file_rule_actor.handle),
                git_commits: Arc::new(git_commit_actor.handle),
            },
            workers: Box::pin(workers),
        })
    }

    pub async fn shutdown(&self) -> Result<(), StorErr> {
        let mut first_err: Option<StorErr> = None;

        self.mark_device_offline(&mut first_err).await;

        record_shutdown(&mut first_err, "device store", self.device.shutdown().await);
        self.shutdown_cfg_insts(&mut first_err).await;
        record_shutdown(
            &mut first_err,
            "deployments store",
            self.deployments.shutdown().await,
        );
        record_shutdown(
            &mut first_err,
            "releases store",
            self.releases.shutdown().await,
        );
        record_shutdown(
            &mut first_err,
            "file rules store",
            self.file_rules.shutdown().await,
        );
        record_shutdown(
            &mut first_err,
            "git commits store",
            self.git_commits.shutdown().await,
        );

        match first_err {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }

    // if the device is online, set it to offline before shutting down
    async fn mark_device_offline(&self, first_err: &mut Option<StorErr>) {
        let device_data = match self.device.read().await {
            Ok(device_data) => device_data,
            Err(err) => {
                error!("failed to read device data during shutdown: {err}");
                first_err.get_or_insert(err.into());
                return;
            }
        };

        match device_data.status {
            models::DeviceStatus::Online => {
                info!("Shutting down device storage, setting device to offline");
                let patch = models::device::Updates::disconnected();
                record_shutdown(
                    first_err,
                    "device offline patch",
                    self.device.patch(patch).await,
                );
            }
            models::DeviceStatus::Offline => {
                info!("Shutting down device storage, device is already offline");
            }
        }
    }

    async fn shutdown_cfg_insts(&self, first_err: &mut Option<StorErr>) {
        record_shutdown(
            first_err,
            "config instance index store",
            self.cfg_insts.index.shutdown().await,
        );
        record_shutdown(
            first_err,
            "config instance content store",
            self.cfg_insts.content.shutdown().await,
        );
    }
}

async fn init_device_storage(
    layout: &StorLayout,
    device_id: String,
) -> Result<SpawnedActor<DeviceStorage>, StorErr> {
    let device_actor = DeviceStorage::spawn_with_default(
        64,
        layout.device(),
        models::Device {
            id: device_id.clone(),
            activated: true,
            status: models::DeviceStatus::Offline,
            ..models::Device::default()
        },
    )
    .await?;

    device_actor
        .handle
        .patch(models::device::Updates {
            status: Some(models::DeviceStatus::Offline),
            ..models::device::Updates::empty()
        })
        .await?;

    Ok(device_actor)
}

struct CfgInstActors {
    index: SpawnedActor<CfgInsts>,
    content: SpawnedActor<CfgInstContent>,
}

async fn init_cfg_inst_storage(
    layout: &StorLayout,
    capacities: Capacities,
) -> Result<CfgInstActors, StorErr> {
    let index = CfgInsts::spawn(64, layout.config_instance_index(), capacities.cfg_insts).await?;

    let content = CfgInstContent::spawn(
        64,
        layout.config_instance_content(),
        capacities.cfg_inst_content,
    )
    .await?;

    Ok(CfgInstActors { index, content })
}

async fn init_deployment_storage(
    layout: &StorLayout,
    capacities: Capacities,
) -> Result<SpawnedActor<Deployments>, StorErr> {
    let deployment_actor =
        Deployments::spawn(64, layout.deployments(), capacities.deployments).await?;
    reset_deployment_retry_state(&deployment_actor.handle).await?;
    Ok(deployment_actor)
}

// The most common reason for a restart is "I fixed the problem, retry now."
async fn reset_deployment_retry_state(deployments: &Deployments) -> Result<(), StorErr> {
    let entries = deployments
        .find_entries_where(|entry| !entry.value.has_clean_retry_state())
        .await?;
    for entry in entries {
        let id = entry.key.clone();
        let mut dpl = entry.value;
        dpl.reset_retry_state();
        deployments
            .write(
                id,
                dpl,
                |old, _| old.is_some_and(|entry| entry.is_dirty),
                Overwrite::Allow,
            )
            .await?;
    }
    Ok(())
}
