// internal crates
use crate::deploy::{errors::*, fsm};
use crate::disk;
use crate::models;
use crate::trace;

pub(crate) async fn read_deployments(
    storage: &disk::Deployments,
) -> Result<Categorized, DeployErr> {
    let target_deployed = find_target_deployed(storage).await?;
    let tgt_dpl_id = target_deployed.as_ref().map(|dpl| dpl.id.clone());

    let mut categorized = Categorized {
        none: Vec::new(),
        wait: Vec::new(),
        target_deployed,
        remove: Vec::new(),
        archive: Vec::new(),
    };

    let deployments = storage
        .find_where(move |dpl| fsm::next_action(dpl) != fsm::NextAction::None)
        .await?;

    for dpl in deployments.into_iter() {
        if tgt_dpl_id.as_ref() == Some(&dpl.id) {
            continue;
        }
        match fsm::next_action(&dpl) {
            fsm::NextAction::None => {
                categorized.none.push(dpl.clone());
            }
            fsm::NextAction::Wait(_) => {
                categorized.wait.push(dpl.clone());
            }
            fsm::NextAction::Deploy => {
                return Err(unexpected_deploy_err(dpl.id, tgt_dpl_id));
            }
            fsm::NextAction::Remove => {
                categorized.remove.push(dpl.clone());
            }
            fsm::NextAction::Archive => {
                categorized.archive.push(dpl.clone());
            }
        }
    }
    Ok(categorized)
}

fn unexpected_deploy_err(
    id: models::DeploymentID,
    target_id: Option<models::DeploymentID>,
) -> DeployErr {
    let Some(target_id) = target_id else {
        let msg = "found unexpected deployment desiring to be deployed which did not match \
                   initial target deployment criteria";
        return GenericErr {
            msg: msg.to_string(),
            trace: trace!(),
        }
        .into();
    };
    ConflictingDeploymentsErr {
        ids: vec![id, target_id],
        trace: trace!(),
    }
    .into()
}

async fn find_target_deployed(
    storage: &disk::Deployments,
) -> Result<Option<models::Deployment>, DeployErr> {
    let target_deployed = storage
        .find_where(|dpl| {
            dpl.target_status == models::DplTarget::Deployed
                && dpl.error_status != models::DplErrStatus::Failed
        })
        .await?;
    if target_deployed.len() > 1 {
        return Err(ConflictingDeploymentsErr {
            ids: target_deployed.iter().map(|dpl| dpl.id.clone()).collect(),
            trace: trace!(),
        }
        .into());
    }
    Ok(target_deployed.into_iter().next())
}

pub(crate) struct Categorized {
    none: Vec<models::Deployment>,
    wait: Vec<models::Deployment>,
    pub(crate) target_deployed: Option<models::Deployment>,
    pub(crate) remove: Vec<models::Deployment>,
    archive: Vec<models::Deployment>,
}

impl Categorized {
    pub(crate) fn without_target(&self) -> Vec<models::Deployment> {
        self.none
            .iter()
            .chain(self.wait.iter())
            .chain(self.remove.iter())
            .chain(self.archive.iter())
            .cloned()
            .collect()
    }

    pub(crate) fn without_target_or_removing(&self) -> Vec<models::Deployment> {
        self.none
            .iter()
            .chain(self.wait.iter())
            .chain(self.archive.iter())
            .cloned()
            .collect()
    }
}
