// standard crates
use std::collections::HashMap;
use std::time::SystemTime;

// internal crates
use crate::data_uploads::scan::{
    errors::*,
    state::{Candidate, Config, Observation, RuleState, StableFile},
};
use crate::filesys::{errors::*, files, File, PathExt};
use crate::models::Deployment;
use crate::trace;

// external crates
use chrono::{DateTime, Utc};
use tracing::{info, warn};

pub struct Options {
    pub prune_threshold: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            prune_threshold: 1000,
        }
    }
}

pub(crate) struct RuleScanner {
    state: RuleState,
    prune_threshold: usize,
}

impl RuleScanner {
    pub(crate) async fn new(
        config: Config,
        now: DateTime<Utc>,
        options: Options,
    ) -> Result<Self, ScanErr> {
        let mut state = RuleState::new(config);
        let globbed = files::glob(&state.cfg.rule.source.glob)?;
        state.preexisting = discover_preexisting(&state, &globbed, now).await;
        Ok(Self::from_state(state, options))
    }

    pub(crate) fn from_state(state: RuleState, options: Options) -> Self {
        Self {
            state,
            prune_threshold: options.prune_threshold,
        }
    }

    pub(crate) fn state(&self) -> &RuleState {
        &self.state
    }

    pub(crate) fn rule(&self) -> &crate::models::FileRule {
        self.state.rule()
    }

    #[cfg(test)]
    pub(crate) fn ledger_count(&self) -> usize {
        self.state.ledger_count()
    }

    pub(crate) fn has_candidates(&self) -> bool {
        self.state.has_candidates()
    }

    pub(crate) fn set_deployment(&mut self, deployment: Deployment) {
        self.state.cfg.deployment = deployment;
    }

    pub(crate) async fn discover_candidates(&mut self, now: DateTime<Utc>) -> Result<(), ScanErr> {
        let globbed = files::glob(&self.state.cfg.rule.source.glob)?;
        let candidates = discover_candidates(&self.state, &globbed, now).await;
        if !candidates.is_empty() {
            let count = candidates.len();
            info!("scan: discovered {count} new candidate file(s)");
        }
        self.state.candidates.extend(
            candidates
                .into_iter()
                .map(|candidate| (candidate.file.clone(), candidate)),
        );
        self.state.prune_ledger(&globbed, self.prune_threshold);
        Ok(())
    }

    pub(crate) async fn evaluate_candidates(
        &mut self,
        now: DateTime<Utc>,
    ) -> Result<Vec<StableFile>, ScanErr> {
        let mut stable_files = Vec::new();
        let candidates = self.state.candidates.clone();
        for candidate in candidates.values() {
            let outcome = match eval_candidate(&self.state, candidate, now).await {
                Ok(outcome) => outcome,
                Err(err) => {
                    warn!("skipping candidate {} this tick: {err}", candidate.file);
                    continue;
                }
            };
            stable_files.extend(self.settle_candidate(&candidate.file, outcome));
        }
        Ok(stable_files)
    }

    fn settle_candidate(&mut self, file: &File, outcome: Outcome) -> Option<StableFile> {
        match outcome {
            Outcome::WaitForStabilityWindow => None,
            Outcome::Unstable => {
                self.state.candidates.remove(file);
                None
            }
            Outcome::AlreadyInLedger { mtime } => {
                info!("scan: {file} unchanged since last stable version; in ledger");
                self.state.candidates.remove(file);
                if let Some(entry) = self.state.latest_ledger_entry_mut(file) {
                    entry.push_mtime_alias(mtime.into());
                }
                None
            }
            Outcome::Stable(stable_file) => {
                let digest = &stable_file.digest;
                let size = stable_file.size;
                info!("scan: {file} became stable (digest {digest}, size {size})");
                self.state.candidates.remove(file);
                self.state
                    .ledger
                    .entry(file.clone())
                    .or_default()
                    .push(stable_file.clone());
                Some(stable_file)
            }
        }
    }
}

async fn discover_preexisting(
    state: &RuleState,
    globbed: &[File],
    now: DateTime<Utc>,
) -> HashMap<File, Observation> {
    observe_untracked(state, globbed, now)
        .await
        .into_iter()
        .collect()
}

async fn discover_candidates(
    state: &RuleState,
    globbed: &[File],
    now: DateTime<Utc>,
) -> Vec<Candidate> {
    observe_untracked(state, globbed, now)
        .await
        .into_iter()
        .filter(|(_, obs)| !state.is_preexisting(obs) && !state.is_latest_ledger_entry(obs))
        .map(|(file, first_obs)| Candidate { file, first_obs })
        .collect()
}

async fn observe_untracked(
    state: &RuleState,
    globbed: &[File],
    now: DateTime<Utc>,
) -> Vec<(File, Observation)> {
    let mut observed = Vec::new();
    for file in globbed {
        if state.is_candidate(file) {
            continue;
        }
        let observation = match observe_file(state, file.clone(), now).await {
            Ok(observation) => observation,
            Err(err) => {
                warn!("skipping unreadable file {}: {err}", file.path().display());
                continue;
            }
        };
        observed.push((file.clone(), observation));
    }
    observed
}

enum Outcome {
    WaitForStabilityWindow,
    Unstable,
    AlreadyInLedger { mtime: SystemTime },
    Stable(StableFile),
}

async fn eval_candidate(
    state: &RuleState,
    candidate: &Candidate,
    now: DateTime<Utc>,
) -> Result<Outcome, ScanErr> {
    if !has_stability_window_elapsed(state, candidate, now) {
        return Ok(Outcome::WaitForStabilityWindow);
    }

    if !candidate.file.exists() {
        return Ok(Outcome::Unstable);
    }

    let observation = observe_file(state, candidate.file.clone(), now).await?;
    determine_stability(state, candidate, &observation).await
}

async fn observe_file(
    state: &RuleState,
    file: File,
    timestamp: DateTime<Utc>,
) -> Result<Observation, ScanErr> {
    let meta = files::metadata(&file).await?;
    let mtime = meta.modified().map_err(|source| {
        ScanErr::FileSysErr(FileSysErr::FileMetadataErr(FileMetadataErr {
            file: file.clone(),
            source: Box::new(source),
            trace: trace!(),
        }))
    })?;
    Ok(Observation {
        file,
        timestamp,
        size: meta.len(),
        mtime,
        deployment_id: state.cfg.deployment.id.clone(),
        file_rule_id: state.cfg.rule.id.clone(),
    })
}

fn has_stability_window_elapsed(
    state: &RuleState,
    candidate: &Candidate,
    now: DateTime<Utc>,
) -> bool {
    let window = state.cfg.rule.source.stability_window_secs;
    let stable_since = candidate.first_obs.timestamp;
    now.signed_duration_since(stable_since).num_seconds() >= window
}

async fn determine_stability(
    state: &RuleState,
    candidate: &Candidate,
    observation: &Observation,
) -> Result<Outcome, ScanErr> {
    if !is_metadata_stable(candidate, observation) {
        return Ok(Outcome::Unstable);
    }
    // lint:allow(funccomment) — TODO(https://linear.app/mirurobotics/issue/ENG-1272): verify file footers
    differs_from_previous(state, candidate, observation).await
}

fn is_metadata_stable(candidate: &Candidate, observation: &Observation) -> bool {
    candidate.first_obs.equal_metadata(observation)
}

async fn differs_from_previous(
    state: &RuleState,
    candidate: &Candidate,
    observation: &Observation,
) -> Result<Outcome, ScanErr> {
    let digest = files::sha256(&candidate.file).await?;
    if let Some(previous) = find_previous_stable_file(state, candidate) {
        if digest == previous.digest {
            return Ok(Outcome::AlreadyInLedger {
                mtime: observation.mtime,
            });
        }
    }
    Ok(Outcome::Stable(build_stable_file(
        candidate,
        observation.timestamp,
        digest,
    )))
}

fn build_stable_file(
    candidate: &Candidate,
    last_observed_at: DateTime<Utc>,
    digest: Digest,
) -> StableFile {
    let first_obs = &candidate.first_obs;
    StableFile {
        file: candidate.file.clone(),
        size: first_obs.size,
        digest,
        mtime: first_obs.mtime.into(),
        mtime_aliases: vec![],
        first_observed_at: first_obs.timestamp,
        last_observed_at,
        deployment_id: first_obs.deployment_id.clone(),
        file_rule_id: first_obs.file_rule_id.clone(),
    }
}

type Digest = String;

fn find_previous_stable_file<'a>(
    state: &'a RuleState,
    candidate: &Candidate,
) -> Option<&'a StableFile> {
    state
        .ledger
        .get(&candidate.file)
        .and_then(|stable_files| stable_files.last())
}

#[cfg(test)]
#[path = "rule_tests.rs"]
mod tests;
