// internal crates
use crate::deploy::apply;
use crate::disk;
use crate::events;
use crate::filesys::Overwrite;
use crate::http;
use crate::models::{self, deployment::DplActivity};
use crate::sync::errors::*;
use crate::trace;
use backend_api::models::{
    self as backend_client, DeploymentActivityStatus as BackendActivityStatus,
    UpdateDeploymentRequest,
};

// external crates
use futures::stream::{self, StreamExt};
use tracing::{debug, error};

// Bounds in-flight backend requests per sync phase on a constrained device.
const MAX_CONCURRENT_REQUESTS: usize = 4;

// =================================== SYNC ======================================== //
pub struct SyncArgs<'a, HTTPClientT> {
    pub http_client: &'a HTTPClientT,
    pub storage: &'a Storage<'a>,
    pub opts: &'a apply::DeployOpts,
    pub token: &'a str,
    pub event_hub: &'a events::EventHub,
}

pub struct Storage<'a> {
    pub deployments: &'a disk::Deployments,
    pub cfg_insts: disk::CfgInstRef<'a>,
    pub releases: &'a disk::Releases,
    pub git_commits: &'a disk::GitCommits,
    pub file_rules: &'a disk::FileRules,
}

impl<'a> Storage<'a> {
    pub fn apply_storage(&self) -> apply::Storage<'a> {
        apply::Storage {
            deployments: self.deployments,
            cfg_insts: disk::CfgInstRef {
                index: self.cfg_insts.index,
                content: self.cfg_insts.content,
            },
            releases: self.releases,
            file_rules: self.file_rules,
        }
    }
}

pub async fn sync<HTTPClientT: http::ClientI>(
    args: &SyncArgs<'_, HTTPClientT>,
) -> Result<Option<chrono::TimeDelta>, SyncErr> {
    let mut errors = Vec::new();

    debug!("pulling deployments from server");
    if let Err(e) = pull_deployments(args.http_client, args.storage, args.token).await {
        error!("Failed to pull deployments: {e}");
        errors.push(e);
    }

    debug!("pulling content for config instances");
    if let Err(e) = pull_content_for_cfg_insts(args.http_client, args.storage, args.token).await {
        error!("Failed to pull content for config instances: {e}");
        errors.push(e);
    }

    let wait = apply_deployments(args.storage, args.opts, args.event_hub, &mut errors).await;

    debug!("pushing deployment status updates to server");
    if let Err(e) = push_deployments(args.http_client, args.storage.deployments, args.token).await {
        errors.push(e);
    }

    if errors.is_empty() {
        Ok(if wait.is_zero() { None } else { Some(wait) })
    } else {
        Err(SyncErr::SyncErrors(SyncErrors {
            errors,
            trace: trace!(),
        }))
    }
}

// =================================== PULL ======================================== //
// Unlike `pull_content_for_cfg_insts`, this function intentionally short-circuits
// on the first per-deployment error rather than collecting errors and continuing.
// If ingesting a new deployment fails, we must not proceed with a partial view of
// the active set — apply runs off whatever ends up in local storage, and a
// partial pull could cause us to remove the currently-deployed config instances
// before their replacement is fully in place. Aborting the whole pull keeps the
// local state internally consistent and lets the next sync cycle retry from
// scratch.
async fn pull_deployments<'a, HTTPClientT: http::ClientI>(
    http_client: &HTTPClientT,
    storage: &Storage<'a>,
    token: &str,
) -> Result<(), SyncErr> {
    let active_deployments = fetch_active_deployments(http_client, token).await?;
    debug!("found {} active deployments", active_deployments.len());

    for backend_dpl in active_deployments {
        let cfg_insts = backend_dpl.config_instances.clone().ok_or_else(|| {
            SyncErr::CfgInstsNotExpanded(CfgInstsNotExpandedErr {
                deployment_id: backend_dpl.id.clone(),
            })
        })?;
        let cfg_inst_ids = cfg_insts.iter().map(|inst| inst.id.clone()).collect();

        store_expanded_release(storage, &backend_dpl).await?;
        store_deployment(storage.deployments, backend_dpl, cfg_inst_ids).await?;

        for backend_cfg_inst in &cfg_insts {
            let cfg_inst: models::ConfigInstance = backend_cfg_inst.clone().into();
            let cfg_inst_id = cfg_inst.id.clone();
            storage
                .cfg_insts
                .index
                .write_if_absent(cfg_inst_id, cfg_inst, |_, _| false)
                .await?;
        }
    }

    Ok(())
}

async fn fetch_active_deployments<HTTPClientT: http::ClientI>(
    http_client: &HTTPClientT,
    token: &str,
) -> Result<Vec<backend_api::models::Deployment>, SyncErr> {
    let activity_filter = &[
        BackendActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_QUEUED,
        BackendActivityStatus::DEPLOYMENT_ACTIVITY_STATUS_DEPLOYED,
    ];
    let expansions: &[&str] = &[
        "config_instances",
        "release.git_commit",
        "release.file_rules",
    ];
    http::with_retry(|| {
        http::deployments::list_all(
            http_client,
            http::deployments::ListAllParams {
                activity_status: activity_filter,
                expansions,
                token,
            },
        )
    })
    .await
    .map_err(SyncErr::from)
}

async fn pull_content_for_cfg_insts<'a, HTTPClientT: http::ClientI>(
    http_client: &HTTPClientT,
    storage: &Storage<'a>,
    token: &str,
) -> Result<(), SyncErr> {
    let deployments = storage.deployments.entries().await?;
    let mut seen = std::collections::HashSet::new();
    let cfg_inst_ids: Vec<String> = deployments
        .into_iter()
        .flat_map(|deployment| deployment.value.config_instance_ids)
        .filter(|id| seen.insert(id.clone()))
        .collect();

    let cfg_insts = &storage.cfg_insts;
    run_bounded(cfg_inst_ids, move |id| async move {
        pull_cfg_inst_content(http_client, cfg_insts, id, token)
            .await
            .inspect_err(|e| error!("Failed to pull content for config instance: {e}"))
    })
    .await
}

async fn pull_cfg_inst_content<HTTPClientT: http::ClientI>(
    http_client: &HTTPClientT,
    storage: &disk::CfgInstRef<'_>,
    cfg_inst_id: String,
    token: &str,
) -> Result<(), SyncErr> {
    if storage
        .content
        .read_optional(cfg_inst_id.clone())
        .await?
        .is_some()
    {
        return Ok(());
    }

    let content = http::with_retry(|| {
        http::config_instances::get_content(
            http_client,
            http::config_instances::GetContentParams {
                id: &cfg_inst_id,
                token,
            },
        )
    })
    .await?;

    storage
        .content
        .write(cfg_inst_id, content, |_, _| false, Overwrite::Allow)
        .await
        .map_err(SyncErr::from)
}

/// Converts a backend deployment into an agent-side model, merges it with any
/// cached version, and writes it to storage.
///
/// The dirty-flag closure keeps the entry dirty if a prior push attempt failed,
/// ensuring the next push phase retries the update even though the pull just
/// overwrote the value.
async fn store_deployment(
    storage: &disk::Deployments,
    backend_dpl: backend_client::Deployment,
    cfg_inst_ids: Vec<String>,
) -> Result<(), SyncErr> {
    let storage_dpl = models::Deployment::from_backend(backend_dpl, cfg_inst_ids);
    let deployment_id = storage_dpl.id.clone();

    let existing = storage.read_optional(deployment_id.clone()).await?;
    let deployment = resolve_dpl(storage_dpl, existing);

    storage
        .write(
            deployment_id,
            deployment,
            |old, _| old.is_some_and(|entry| entry.is_dirty),
            Overwrite::Allow,
        )
        .await
        .map_err(SyncErr::from)
}

/// Extracts and caches the expanded release, its file rules, and its
/// git_commit from a backend deployment before the deployment itself is stored
/// (which only keeps the release_id reference).
///
/// File rules ride on the expanded release: the syncer always requests
/// `expand=release.file_rules`, so once a release is present a missing
/// `file_rules` array is a contract violation and surfaces as a hard error
/// (mirroring the `config_instances` expansion). The extraction sits before the
/// git_commit early-return so a release lacking a git commit still triggers the
/// required rule check.
///
/// Uses `write_if_absent` because releases, file rules, and git_commits are
/// immutable on the backend — once created, their fields never change. Skipping
/// writes for already-cached entries avoids unnecessary I/O on every sync cycle.
///
/// The file rule ids are linked onto the domain Release (mirroring how
/// `config_instance_ids` are linked onto Deployment) so downstream consumers can
/// resolve the active rule set by traversal rather than scanning the whole
/// append-only file-rules store.
async fn store_expanded_release(
    storage: &Storage<'_>,
    backend_dpl: &backend_client::Deployment,
) -> Result<(), SyncErr> {
    let Some(backend_release) = backend_dpl.release.as_deref() else {
        return Ok(());
    };

    let backend_rules = backend_release.file_rules.clone().ok_or_else(|| {
        SyncErr::FileRulesNotExpanded(FileRulesNotExpandedErr {
            deployment_id: backend_dpl.id.clone(),
        })
    })?;
    let file_rule_ids: Vec<models::FileRuleID> =
        backend_rules.iter().map(|r| r.id.clone()).collect();

    let release = models::Release::from_backend(backend_release.clone(), file_rule_ids);
    let release_id = release.id.clone();
    storage
        .releases
        .write_if_absent(release_id, release, |_, _| false)
        .await?;

    store_file_rules(storage.file_rules, backend_rules).await?;

    let Some(Some(backend_gc)) = &backend_release.git_commit else {
        return Ok(());
    };

    let gc: models::GitCommit = (*backend_gc.clone()).into();
    let gc_id = gc.id.clone();
    storage
        .git_commits
        .write_if_absent(gc_id, gc, |_, _| false)
        .await?;

    Ok(())
}

async fn store_file_rules(
    file_rules: &disk::FileRules,
    backend_rules: Vec<backend_client::BaseFileRule>,
) -> Result<(), SyncErr> {
    for backend_rule in backend_rules {
        let rule: models::FileRule = backend_rule.into();
        let id = rule.id.clone();
        file_rules.write_if_absent(id, rule, |_, _| false).await?;
    }
    Ok(())
}

// Cached deployment entries are intentionally authoritative for all fields except
// `target_status`, which is always taken from the backend payload.
//
// This preserves locally derived state (activity/error transitions, attempts,
// cooldown metadata, and dirty-retry context) while still reacting to backend
// target changes.
fn resolve_dpl(new: models::Deployment, cached: Option<models::Deployment>) -> models::Deployment {
    match cached {
        Some(cached) => models::Deployment {
            target_status: new.target_status,
            updated_at: new.updated_at,
            ..cached
        },
        None => new,
    }
}

// =================================== APPLY ======================================= //
async fn apply_deployments<'a>(
    storage: &'a Storage<'a>,
    opts: &'a apply::DeployOpts,
    event_hub: &'a events::EventHub,
    errors: &mut Vec<SyncErr>,
) -> chrono::TimeDelta {
    debug!("applying deployments");
    let apply_stor = storage.apply_storage();
    let apply_args = apply::Args {
        storage: &apply_stor,
        opts,
    };
    let outcomes = match apply::apply(&apply_args).await {
        Ok(v) => v,
        Err(e) => {
            error!("Failed to apply deployments: {e}");
            errors.push(SyncErr::from(e));
            return chrono::TimeDelta::zero();
        }
    };
    let mut wait: Option<chrono::TimeDelta> = None;
    for outcome in outcomes {
        if let Some(e) = outcome.error {
            error!("error applying deployment {}: {}", outcome.deployment.id, e);
        } else if outcome.transitioned {
            debug!("successfully applied deployment {}", outcome.deployment.id);
            // emit deployment events on success
            emit_deployment_event(event_hub, &outcome.deployment).await;
        }
        if let Some(w) = outcome.wait.filter(|w| *w > chrono::TimeDelta::zero()) {
            wait = Some(wait.map_or(w, |cur_wait| cur_wait.min(w)));
        }
    }
    wait.unwrap_or(chrono::TimeDelta::zero())
}

async fn emit_deployment_event(event_hub: &events::EventHub, deployment: &models::Deployment) {
    match deployment.activity_status {
        DplActivity::Deployed => match events::EventArgs::deployed(deployment) {
            Ok(event) => event_hub.try_publish(event).await,
            Err(e) => error!("failed to build deployed event: {e}"),
        },
        DplActivity::Archived => match events::EventArgs::removed(deployment) {
            Ok(event) => event_hub.try_publish(event).await,
            Err(e) => error!("failed to build removed event: {e}"),
        },
        _ => {}
    }
}

// =================================== PUSH ======================================== //
async fn push_deployments<HTTPClientT: http::ClientI>(
    http_client: &HTTPClientT,
    storage: &disk::Deployments,
    token: &str,
) -> Result<(), SyncErr> {
    let dirty_entries = storage.get_dirty_entries().await?;
    debug!("found {} dirty deployments to push", dirty_entries.len(),);

    run_bounded(dirty_entries, |entry| {
        push_deployment(http_client, storage, entry.value, token)
    })
    .await
}

async fn push_deployment<HTTPClientT: http::ClientI>(
    http_client: &HTTPClientT,
    storage: &disk::Deployments,
    deployment: models::Deployment,
    token: &str,
) -> Result<(), SyncErr> {
    let activity = Some((&deployment.activity_status).into());
    let error_status = Some((&deployment.error_status).into());
    let payload = UpdateDeploymentRequest {
        activity_status: activity,
        error_status,
        deployed_at: deployment.deployed_at.map(|dt| dt.to_rfc3339()),
        archived_at: deployment.archived_at.map(|dt| dt.to_rfc3339()),
    };

    debug!(
        "pushing deployment '{}' updates to server: {:?}",
        deployment.id, payload
    );

    http::with_retry(|| {
        let params = http::deployments::UpdateParams {
            id: &deployment.id,
            updates: &payload,
            token,
        };
        http::deployments::update(http_client, params)
    })
    .await?;

    // mark as clean in storage
    storage
        .write(
            deployment.id.clone(),
            deployment,
            |_, _| false,
            Overwrite::Allow,
        )
        .await
        .map_err(SyncErr::from)
}

// ================================== HELPERS ====================================== //
/// Runs `f` on every item, a bounded number at a time, and gathers every error.
async fn run_bounded<T, F, Fut>(items: Vec<T>, f: F) -> Result<(), SyncErr>
where
    F: FnMut(T) -> Fut,
    Fut: std::future::Future<Output = Result<(), SyncErr>>,
{
    let errors: Vec<SyncErr> = stream::iter(items)
        .map(f)
        .buffer_unordered(MAX_CONCURRENT_REQUESTS)
        .filter_map(|result| async move { result.err() })
        .collect()
        .await;

    if errors.is_empty() {
        Ok(())
    } else {
        Err(SyncErr::SyncErrors(SyncErrors {
            errors,
            trace: trace!(),
        }))
    }
}
