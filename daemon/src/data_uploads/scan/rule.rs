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
#[path = "."]
mod tests {
    use super::*;

    // internal crates
    use crate::data_uploads::scan::state::{Candidate, Config, Observation, RuleState, StableFile};
    use crate::filesys::{Dir, PathExt, WriteOptions};
    use crate::models::{Deployment, FileRule, FileRuleSource, FileRuleUpload};
    use crate::test_utils::filesys::dirs as test_dirs;
    use crate::test_utils::filesys::dirs::TempDir;

    // external crates
    use std::time::SystemTime;

    #[path = "rule_evaluation_tests.rs"]
    mod evaluation;

    #[path = "rule_stability_tests.rs"]
    mod stability;

    #[path = "rule_ledger_tests.rs"]
    mod ledger;

    #[path = "rule_file_tracking_tests.rs"]
    mod file_tracking;

    // ================================ FIXTURES =================================== //
    const HASH_AAAA: &str =
        "sha256:61be55a8e2f6b4e172338bddf184d6dbee29c98853e0a0485ecee7f27b9af0b4";

    fn bare_observation(file: File) -> Observation {
        Observation {
            file,
            timestamp: ts(1000),
            size: 4,
            mtime: SystemTime::UNIX_EPOCH,
            deployment_id: "d".to_string(),
            file_rule_id: "r1".to_string(),
        }
    }

    fn stable_from_obs(
        obs: &Observation,
        digest: &str,
        first_observed_at: DateTime<Utc>,
        last_observed_at: DateTime<Utc>,
    ) -> StableFile {
        StableFile {
            file: obs.file.clone(),
            size: obs.size,
            digest: digest.to_string(),
            mtime: DateTime::<Utc>::from(obs.mtime),
            mtime_aliases: vec![],
            first_observed_at,
            last_observed_at,
            deployment_id: obs.deployment_id.clone(),
            file_rule_id: obs.file_rule_id.clone(),
        }
    }

    fn ledger_entry_matching(obs: &Observation, first_observed_at: DateTime<Utc>) -> StableFile {
        let mut entry = stable_file(obs.file.clone(), first_observed_at);
        entry.size = obs.size;
        entry.mtime = DateTime::<Utc>::from(obs.mtime);
        entry
    }

    fn prior_with_digest(file: File, digest: &str) -> StableFile {
        let mut prev = stable_file(file, ts(900));
        prev.digest = digest.to_string();
        prev
    }

    fn stable_file(file: File, first_observed_at: DateTime<Utc>) -> StableFile {
        StableFile {
            file,
            size: 4,
            digest: HASH_AAAA.to_string(),
            mtime: ts(0),
            mtime_aliases: vec![],
            first_observed_at,
            last_observed_at: first_observed_at,
            deployment_id: "d".to_string(),
            file_rule_id: "r1".to_string(),
        }
    }

    fn with_mtime_alias(mut entry: StableFile, mtime: SystemTime) -> StableFile {
        entry.mtime_aliases.push(DateTime::<Utc>::from(mtime));
        entry
    }

    fn seed_ledger(state: &mut RuleState, file: &File, entry: StableFile) {
        state.ledger.insert(file.clone(), vec![entry]);
    }

    fn track(state: &mut RuleState, file: &File, obs: Observation) {
        state
            .candidates
            .insert(file.clone(), candidate(file.clone(), obs));
    }

    fn assert_retired_with_ledger(scanner: &RuleScanner, file: &File, history: Vec<StableFile>) {
        assert!(!scanner.state.candidates.contains_key(file));
        assert_eq!(scanner.state.ledger.get(file), Some(&history));
    }

    fn assert_stable(outcome: Outcome) {
        assert!(matches!(outcome, Outcome::Stable(sf) if sf.digest == HASH_AAAA));
    }

    fn assert_already_in_ledger(outcome: Outcome) {
        assert!(matches!(outcome, Outcome::AlreadyInLedger { .. }));
    }

    fn assert_unstable(outcome: Outcome) {
        assert!(matches!(outcome, Outcome::Unstable));
    }

    struct Case {
        _dir: TempDir,
        file: File,
        state: RuleState,
        obs: Observation,
        cand: Candidate,
    }

    async fn case(name: &str, window: i64) -> Case {
        let dir = test_dirs::temp("testing").unwrap();
        let file = write(&dir, name, b"aaaa").await;
        let state = RuleState::new(config("d", "r1", &glob_for(&dir), window));
        let obs = observation(&state, file.clone(), ts(1000)).await;
        let cand = candidate(file.clone(), obs.clone());
        Case {
            _dir: dir,
            file,
            state,
            obs,
            cand,
        }
    }

    fn ts(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(secs, 0).unwrap()
    }

    async fn write(dir: &Dir, name: &str, bytes: &[u8]) -> File {
        let file = dir.file(name);
        write_file(&file, bytes).await;
        file
    }

    async fn write_file(file: &File, bytes: &[u8]) {
        files::write_bytes(file, bytes, WriteOptions::OVERWRITE_ATOMIC)
            .await
            .unwrap();
    }

    fn candidate(file: File, obs: Observation) -> Candidate {
        Candidate {
            file,
            first_obs: obs,
        }
    }

    async fn state_with_preexisting(cfg: Config, file: File, now: DateTime<Utc>) -> RuleState {
        let mut state = RuleState::new(cfg);
        let obs = observation(&state, file.clone(), now).await;
        state.preexisting.insert(file, obs);
        state
    }

    async fn observation(state: &RuleState, file: File, timestamp: DateTime<Utc>) -> Observation {
        observe_file(state, file, timestamp).await.unwrap()
    }

    async fn scanner_new(dir: &Dir, window: i64, now: DateTime<Utc>) -> RuleScanner {
        RuleScanner::new(
            config("d", "r1", &glob_for(dir), window),
            now,
            Options::default(),
        )
        .await
        .unwrap()
    }

    fn config(dpl_id: &str, rule_id: &str, glob: &str, window: i64) -> Config {
        Config {
            deployment: deployment(dpl_id),
            rule: rule(rule_id, glob, window),
        }
    }

    fn deployment(id: &str) -> Deployment {
        Deployment {
            id: id.to_string(),
            ..Default::default()
        }
    }

    fn rule(rule_id: &str, glob: &str, window: i64) -> FileRule {
        FileRule {
            id: rule_id.to_string(),
            upload: Some(FileRuleUpload {
                upload_collection_id: format!("{rule_id}-coll"),
                ..Default::default()
            }),
            source: FileRuleSource {
                glob: glob.to_string(),
                stability_window_secs: window,
            },
            ..Default::default()
        }
    }

    fn glob_for(dir: &Dir) -> String {
        format!("{}/*.mcap", dir.path().display())
    }
}
