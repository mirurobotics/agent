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
        // Iterate a clone so we can mutate `self.state` (candidate set + ledger)
        // inside the loop without a borrow conflict. The candidate set holds only
        // in-flight files, and each iteration hashes file contents anyway, so the
        // clone is negligible.
        let candidates = self.state.candidates.clone();
        for candidate in candidates.values() {
            let outcome = match eval_candidate(&self.state, candidate, now).await {
                Ok(outcome) => outcome,
                Err(err) => {
                    // leave the candidate tracked so a later tick can retry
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
            // the window has not elapsed; keep the candidate for a later tick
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
        // file was deleted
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
    // The candidate's stored observation is the "observation at discovery".
    let stable_since = candidate.first_obs.timestamp;
    now.signed_duration_since(stable_since).num_seconds() >= window
}

async fn determine_stability(
    state: &RuleState,
    candidate: &Candidate,
    observation: &Observation,
) -> Result<Outcome, ScanErr> {
    // Compare the observation taken at discovery against the one taken now.
    if !is_metadata_stable(candidate, observation) {
        return Ok(Outcome::Unstable);
    }
    // TODO(https://linear.app/mirurobotics/issue/ENG-1272): add file footer verification for various file types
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
    // A new digest (or no prior ledger entry at all) is a new stable version.
    let digest = files::sha256(&candidate.file).await?;
    if let Some(previous) = find_previous_stable_file(state, candidate) {
        if digest == previous.digest {
            // Content unchanged since the latest ledger entry.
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
mod tests {
    use super::*;

    // internal crates
    use crate::data_uploads::scan::state::{Candidate, Config, Observation, RuleState, StableFile};
    use crate::filesys::{dirs, Dir, PathExt, WriteOptions};
    use crate::models::{Deployment, FileRule, FileRuleSource, FileRuleUpload};
    use crate::test_utils::filesys::dirs as test_dirs;
    use crate::test_utils::filesys::dirs::TempDir;

    // external crates
    use std::time::SystemTime;

    // ================================ FIXTURES =================================== //
    const HASH_AAAA: &str =
        "sha256:61be55a8e2f6b4e172338bddf184d6dbee29c98853e0a0485ecee7f27b9af0b4";

    const HASH_BBBB: &str =
        "sha256:81cc5b17018674b401b42f35ba07bb79e211239c23bffe658da1577e3e646877";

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

    // ============================ M1: CONSTRUCTION ============================== //
    mod construction {
        use super::*;

        #[tokio::test]
        async fn new_snapshots_present_file_as_preexisting() {
            let dir = test_dirs::temp("testing").unwrap();
            let file = write(&dir, "a.mcap", b"aaaa").await;
            let cfg = config("d", "r1", &glob_for(&dir), 10);
            let mut scanner = RuleScanner::new(cfg.clone(), ts(1000), Options::default())
                .await
                .unwrap();

            let expected_state = state_with_preexisting(cfg, file, ts(1000)).await;
            assert_eq!(scanner.state, expected_state);

            scanner.discover_candidates(ts(1001)).await.unwrap();
            assert!(scanner.state.candidates.is_empty());
            assert_eq!(scanner.state, expected_state);
        }
    }

    // =========================== M2: set_deployment ============================= //
    mod set_deployment {
        use super::*;

        #[tokio::test]
        async fn late_file_survives_deployment_refresh() {
            let dir = test_dirs::temp("testing").unwrap();
            let mut scanner = scanner_new(&dir, 0, ts(1000)).await;

            let late_file = write(&dir, "late.mcap", b"aaaa").await;
            scanner.set_deployment(deployment("d2"));

            assert_eq!(scanner.state.cfg.deployment.id, "d2");
            assert!(scanner.state.preexisting.is_empty());

            scanner.discover_candidates(ts(1001)).await.unwrap();
            assert!(scanner.state.candidates.contains_key(&late_file));
        }

        // Observations made after a deployment refresh stamp the new deployment id.
        #[tokio::test]
        async fn subsequent_observations_carry_new_deployment() {
            let dir = test_dirs::temp("testing").unwrap();
            let mut scanner = scanner_new(&dir, 0, ts(1000)).await;
            scanner.set_deployment(deployment("d2"));

            write(&dir, "a.mcap", b"aaaa").await;
            scanner.discover_candidates(ts(1001)).await.unwrap();
            let stable = scanner.evaluate_candidates(ts(1002)).await.unwrap();

            assert_eq!(stable.len(), 1);
            assert_eq!(stable[0].deployment_id, "d2");
        }

        // A tracked candidate stays tracked across a deployment refresh.
        #[tokio::test]
        async fn preserves_candidates() {
            let dir = test_dirs::temp("testing").unwrap();
            let candidate_file = write(&dir, "pre.mcap", b"aaaa").await;
            let mut scanner = scanner_new(&dir, 0, ts(1000)).await;

            write_file(&candidate_file, b"bbbbbbbb").await;
            scanner.discover_candidates(ts(1001)).await.unwrap();
            assert!(scanner.state.candidates.contains_key(&candidate_file));

            scanner.set_deployment(deployment("d2"));
            assert!(scanner.state.candidates.contains_key(&candidate_file));
        }
    }

    // ============================== M3: DISCOVERY ============================== //
    mod discovery {
        use super::*;

        // A preexisting file whose metadata is unchanged is never promoted.
        #[tokio::test]
        async fn unchanged_preexisting_not_promoted() {
            let dir = test_dirs::temp("testing").unwrap();
            write(&dir, "pre.mcap", b"aaaa").await;
            let mut scanner = scanner_new(&dir, 0, ts(1000)).await;

            scanner.discover_candidates(ts(1001)).await.unwrap();
            assert!(scanner.state.candidates.is_empty());
        }

        // A preexisting file whose size changed is promoted to a candidate.
        #[tokio::test]
        async fn changed_preexisting_promoted() {
            let dir = test_dirs::temp("testing").unwrap();
            let file = write(&dir, "pre.mcap", b"aaaa").await;
            let mut scanner = scanner_new(&dir, 0, ts(1000)).await;

            write_file(&file, b"bbbbbbbb").await;
            scanner.discover_candidates(ts(1001)).await.unwrap();
            assert_eq!(scanner.state.candidates.len(), 1);
        }

        // A file that appears after scanner creation is discovered as a candidate.
        #[tokio::test]
        async fn new_file_adds_to_candidates() {
            let dir = test_dirs::temp("testing").unwrap();
            let cfg = config("d", "r1", &glob_for(&dir), 0);
            let mut scanner = RuleScanner::new(cfg.clone(), ts(1000), Options::default())
                .await
                .unwrap();
            assert_eq!(scanner.state, RuleState::new(cfg.clone()));

            let file = write(&dir, "new.mcap", b"aaaa").await;
            scanner.discover_candidates(ts(1001)).await.unwrap();
            assert_eq!(scanner.state.candidates.len(), 1);

            let mut expected_state = RuleState::new(cfg);
            expected_state.candidates.insert(
                file.clone(),
                candidate(
                    file.clone(),
                    observation(&expected_state, file, ts(1001)).await,
                ),
            );
            assert_eq!(scanner.state, expected_state);
        }

        // An already-tracked candidate is not re-added on a second discover pass.
        #[tokio::test]
        async fn tracked_candidate_not_readded() {
            let dir = test_dirs::temp("testing").unwrap();
            let file = write(&dir, "pre.mcap", b"aaaa").await;
            let mut scanner = scanner_new(&dir, 0, ts(1000)).await;

            write_file(&file, b"bbbbbbbb").await;
            scanner.discover_candidates(ts(1001)).await.unwrap();
            assert_eq!(scanner.state.candidates.len(), 1);

            scanner.discover_candidates(ts(1002)).await.unwrap();
            assert_eq!(scanner.state.candidates.len(), 1);
        }

        // A file whose on-disk size+mtime match the latest ledger entry is skipped
        // at discovery (already reported, untouched).
        #[tokio::test]
        async fn discovery_skips_latest_ledger_entry() {
            let dir = test_dirs::temp("testing").unwrap();
            let file = write(&dir, "led.mcap", b"aaaa").await;
            let mut state = RuleState::new(config("d", "r1", &glob_for(&dir), 0));
            let obs = observation(&state, file.clone(), ts(1000)).await;
            seed_ledger(&mut state, &file, ledger_entry_matching(&obs, ts(900)));
            let mut scanner = RuleScanner::from_state(state, Options::default());

            scanner.discover_candidates(ts(1001)).await.unwrap();
            assert!(scanner.state.candidates.is_empty());
        }
    }

    // ========================= M4: STABILITY WINDOWS ========================== //
    mod stability_window {
        use super::*;

        #[tokio::test]
        async fn elapsed_at_boundary() {
            let case = case("w.mcap", 10).await;
            assert!(has_stability_window_elapsed(
                &case.state,
                &case.cand,
                ts(1010)
            ));
        }

        #[tokio::test]
        async fn not_elapsed_one_second_short() {
            let case = case("w.mcap", 10).await;
            assert!(!has_stability_window_elapsed(
                &case.state,
                &case.cand,
                ts(1009)
            ));
        }

        #[tokio::test]
        async fn window_zero_at_first_timestamp() {
            let case = case("w.mcap", 0).await;
            assert!(has_stability_window_elapsed(
                &case.state,
                &case.cand,
                ts(1000)
            ));
        }
    }

    mod is_metadata_stable {
        use super::*;

        // external crates
        use std::time::Duration;

        #[test]
        fn unchanged() {
            let file = File::new("/none/x.mcap");
            let base = bare_observation(file.clone());
            let cand = candidate(file, base.clone());
            assert!(is_metadata_stable(&cand, &base));
        }

        #[test]
        fn size_differs() {
            let file = File::new("/none/x.mcap");
            let base = bare_observation(file.clone());
            let cand = candidate(file, base.clone());
            let mut diff_size = base;
            diff_size.size = 5;
            assert!(!is_metadata_stable(&cand, &diff_size));
        }

        #[test]
        fn mtime_differs() {
            let file = File::new("/none/x.mcap");
            let base = bare_observation(file.clone());
            let cand = candidate(file, base.clone());
            let mut diff_mtime = base;
            diff_mtime.mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1);
            assert!(!is_metadata_stable(&cand, &diff_mtime));
        }
    }

    // ===================== M5: find_previous_stable_file ====================== //
    mod find_previous_stable_file {
        use super::*;

        #[test]
        fn absent() {
            let file = File::new("/none/s.mcap");
            let state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));
            let cand = candidate(file.clone(), bare_observation(file));
            assert_eq!(super::find_previous_stable_file(&state, &cand), None);
        }

        #[test]
        fn returns_last_ledger_entry() {
            let file = File::new("/none/s.mcap");
            let mut state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));
            let first = stable_file(file.clone(), ts(900));
            let last = stable_file(file.clone(), ts(1000));
            state.ledger.insert(file.clone(), vec![first, last.clone()]);
            let cand = candidate(file.clone(), bare_observation(file));
            assert_eq!(super::find_previous_stable_file(&state, &cand), Some(&last));
        }
    }

    // ======================= M6: differs_from_previous ======================== //
    mod differs_from_previous {
        use super::*;

        #[tokio::test]
        async fn no_previous() {
            let case = case("s.mcap", 0).await;
            assert_stable(
                super::differs_from_previous(&case.state, &case.cand, &case.obs)
                    .await
                    .unwrap(),
            );
        }

        #[tokio::test]
        async fn previous_same_digest_dedup() {
            let mut case = case("s.mcap", 0).await;
            seed_ledger(
                &mut case.state,
                &case.file,
                prior_with_digest(case.file.clone(), HASH_AAAA),
            );
            assert_already_in_ledger(
                super::differs_from_previous(&case.state, &case.cand, &case.obs)
                    .await
                    .unwrap(),
            );
        }

        #[tokio::test]
        async fn previous_different_digest_reports_new_version() {
            let mut case = case("s.mcap", 0).await;
            seed_ledger(
                &mut case.state,
                &case.file,
                prior_with_digest(
                    case.file.clone(),
                    "sha256:0000000000000000000000000000000000000000000000000000000000000000",
                ),
            );
            assert_stable(
                super::differs_from_previous(&case.state, &case.cand, &case.obs)
                    .await
                    .unwrap(),
            );
        }

        // Same size + same digest as the latest ledger entry => already reported.
        #[tokio::test]
        async fn previous_same_size_dedup() {
            let mut case = case("s.mcap", 0).await;
            seed_ledger(
                &mut case.state,
                &case.file,
                stable_file(case.file.clone(), ts(900)),
            );
            assert_already_in_ledger(
                super::differs_from_previous(&case.state, &case.cand, &case.obs)
                    .await
                    .unwrap(),
            );
        }

        // Size no longer gates: a different-size prior with a different digest still
        // reports a new version (digest change decides).
        #[tokio::test]
        async fn previous_size_changed_reports_new_version() {
            let mut case = case("s.mcap", 0).await;
            let mut prev = prior_with_digest(
                case.file.clone(),
                "sha256:0000000000000000000000000000000000000000000000000000000000000000",
            );
            prev.size = 99;
            seed_ledger(&mut case.state, &case.file, prev);
            assert_stable(
                super::differs_from_previous(&case.state, &case.cand, &case.obs)
                    .await
                    .unwrap(),
            );
        }
    }

    // =================== M7: determine_stability / outcome =================== //
    mod determine_stability {
        use super::*;

        // external crates
        use std::time::Duration;

        // Metadata short-circuits are owned here; digest/ledger outcomes are covered
        // by differs_from_previous. Keep one happy-path wiring check.
        #[tokio::test]
        async fn short_circuits_on_size_change() {
            let case = case("s.mcap", 0).await;
            let mut changed = case.obs.clone();
            changed.size += 1;
            assert_unstable(
                super::determine_stability(&case.state, &case.cand, &changed)
                    .await
                    .unwrap(),
            );
        }

        #[tokio::test]
        async fn short_circuits_on_mtime_change() {
            let case = case("s.mcap", 0).await;
            let mut changed = case.obs.clone();
            changed.mtime += Duration::from_secs(1);
            assert_unstable(
                super::determine_stability(&case.state, &case.cand, &changed)
                    .await
                    .unwrap(),
            );
        }

        #[tokio::test]
        async fn no_previous_stable() {
            let case = case("s.mcap", 0).await;
            assert_stable(
                super::determine_stability(&case.state, &case.cand, &case.obs)
                    .await
                    .unwrap(),
            );
        }

        #[tokio::test]
        async fn previous_matching_digest_is_already_in_ledger() {
            let mut case = case("s.mcap", 0).await;
            seed_ledger(
                &mut case.state,
                &case.file,
                stable_file(case.file.clone(), ts(900)),
            );
            assert_already_in_ledger(
                super::determine_stability(&case.state, &case.cand, &case.obs)
                    .await
                    .unwrap(),
            );
        }

        #[tokio::test]
        async fn previous_different_digest_reports_new_version() {
            let mut case = case("s.mcap", 0).await;
            seed_ledger(
                &mut case.state,
                &case.file,
                prior_with_digest(
                    case.file.clone(),
                    "sha256:0000000000000000000000000000000000000000000000000000000000000000",
                ),
            );
            assert_stable(
                super::determine_stability(&case.state, &case.cand, &case.obs)
                    .await
                    .unwrap(),
            );
        }
    }

    // ============== M8: eval_candidate / evaluate_candidates =================== //
    mod eval_candidate_fn {
        use super::*;

        // Before the window elapses, evaluation waits.
        #[tokio::test]
        async fn not_yet_elapsed_waits() {
            let case = case("wait.mcap", 10).await;
            let action = eval_candidate(&case.state, &case.cand, ts(1009))
                .await
                .unwrap();
            assert!(matches!(action, Outcome::WaitForStabilityWindow));
        }

        // A candidate whose file was deleted hits the Unstable (deleted) branch —
        // reachable directly but awkward through the actor.
        #[tokio::test]
        async fn deleted_file_is_unstable() {
            let case = case("gone.mcap", 10).await;
            files::delete(&case.file).await.unwrap();
            let action = eval_candidate(&case.state, &case.cand, ts(1010))
                .await
                .unwrap();
            assert!(matches!(action, Outcome::Unstable));
        }

        // A stable candidate produces a StableFile with the expected payload.
        #[tokio::test]
        async fn stable_payload_fields() {
            let dir = test_dirs::temp("testing").unwrap();
            let file = write(&dir, "e.mcap", b"aaaa").await;
            let state = RuleState::new(config("dpl-1", "r1", &glob_for(&dir), 10));
            let obs = observation(&state, file.clone(), ts(1000)).await;
            let expected = stable_from_obs(&obs, HASH_AAAA, ts(1000), ts(1010));
            let cand = candidate(file, obs);

            let action = eval_candidate(&state, &cand, ts(1010)).await.unwrap();
            let Outcome::Stable(stable_file) = action else {
                panic!("expected Stable");
            };
            assert_eq!(stable_file, expected);
        }
    }

    mod eval_candidate_method {
        use super::*;

        // Re-evaluating a file already in the ledger with identical content emits
        // nothing, leaves the ledger history unchanged, retires the candidate, and
        // records the fresh mtime as an alias on the latest ledger entry.
        #[tokio::test]
        async fn evaluate_dedups_unchanged_ledgered_file() {
            let mut case = case("ins.mcap", 10).await;
            let prior = stable_file(case.file.clone(), ts(900));
            let expected = with_mtime_alias(prior.clone(), case.obs.mtime);
            seed_ledger(&mut case.state, &case.file, prior);
            track(&mut case.state, &case.file, case.obs.clone());
            let file = case.file.clone();
            let mut scanner = RuleScanner::from_state(case.state, Options::default());

            assert!(scanner
                .evaluate_candidates(ts(1010))
                .await
                .unwrap()
                .is_empty());
            assert_retired_with_ledger(&scanner, &file, vec![expected]);
        }

        // A new Stable version appends onto existing ledger history: the prior
        // entry is preserved, the candidate is retired, and history is [prior, new].
        #[tokio::test]
        async fn evaluate_appends_new_version_preserving_prior() {
            let mut case = case("ver.mcap", 10).await;
            let prior = stable_file(case.file.clone(), ts(900));
            seed_ledger(&mut case.state, &case.file, prior.clone());

            write_file(&case.file, b"bbbb").await;
            let changed = observation(&case.state, case.file.clone(), ts(1000)).await;
            let expected = stable_from_obs(&changed, HASH_BBBB, ts(1000), ts(1010));
            track(&mut case.state, &case.file, changed);
            let file = case.file.clone();
            let mut scanner = RuleScanner::from_state(case.state, Options::default());

            assert_eq!(
                scanner.evaluate_candidates(ts(1010)).await.unwrap(),
                vec![expected.clone()]
            );
            assert_retired_with_ledger(&scanner, &file, vec![prior, expected]);
        }

        // evaluate_candidates drops an Unstable (deleted) candidate: nothing
        // reported, the candidate removed, the ledger untouched.
        #[tokio::test]
        async fn evaluate_drops_unstable() {
            let mut case = case("drop.mcap", 10).await;
            track(&mut case.state, &case.file, case.obs.clone());
            files::delete(&case.file).await.unwrap();
            let file = case.file.clone();
            let mut scanner = RuleScanner::from_state(case.state, Options::default());

            assert!(scanner
                .evaluate_candidates(ts(1010))
                .await
                .unwrap()
                .is_empty());
            assert!(!scanner.state.candidates.contains_key(&file));
            assert!(scanner.state.ledger.is_empty());
        }

        // A ledgered file is reported once: the first tick emits it and retires the
        // candidate; re-promoting the same content and ticking again emits nothing
        // and does not grow the ledger history.
        #[tokio::test]
        async fn reevaluate_dedups_unchanged_file() {
            let mut case = case("dedup.mcap", 10).await;
            let expected = stable_from_obs(&case.obs, HASH_AAAA, ts(1000), ts(1010));
            track(&mut case.state, &case.file, case.obs.clone());
            let file = case.file.clone();
            let mut scanner = RuleScanner::from_state(case.state, Options::default());

            assert_eq!(
                scanner.evaluate_candidates(ts(1010)).await.unwrap(),
                vec![expected.clone()]
            );
            assert_retired_with_ledger(&scanner, &file, vec![expected.clone()]);

            // re-promote the same (unchanged) content and tick again. The
            // observed mtime equals the ledger entry's primary mtime, so the
            // AlreadyInLedger alias is deduped away — history is unchanged.
            track(&mut scanner.state, &file, case.obs.clone());
            assert!(scanner
                .evaluate_candidates(ts(1020))
                .await
                .unwrap()
                .is_empty());
            assert_retired_with_ledger(&scanner, &file, vec![expected]);
        }

        // A file reported once via the full discover -> evaluate cycle is not
        // re-discovered or re-emitted on later ticks; its ledger stays length 1.
        #[tokio::test]
        async fn static_reported_file_goes_quiet_across_ticks() {
            let dir = test_dirs::temp("testing").unwrap();
            write(&dir, "static.mcap", b"aaaa").await;
            // window 0 so the appearing file is immediately stable, but note it is
            // preexisting at creation — create the scanner first, then the file.
            let mut scanner = scanner_new(&dir, 0, ts(1000)).await;

            let file = write(&dir, "new.mcap", b"aaaa").await;
            scanner.discover_candidates(ts(1001)).await.unwrap();
            let first = scanner.evaluate_candidates(ts(1001)).await.unwrap();
            assert_eq!(first.len(), 1);
            assert_retired_with_ledger(&scanner, &file, first.clone());

            // later tick: the untouched file is skipped at discovery, emits nothing.
            scanner.discover_candidates(ts(1002)).await.unwrap();
            assert!(scanner.state.candidates.is_empty());
            assert!(scanner
                .evaluate_candidates(ts(1002))
                .await
                .unwrap()
                .is_empty());
            assert_eq!(scanner.state.ledger.get(&file), Some(&first));
        }

        // A touched-but-unchanged file (mtime moved, size+digest identical) is
        // evaluated once, retired, and its new mtime recorded as an alias on the
        // latest ledger entry; a later discovery with that aliased mtime is skipped.
        #[tokio::test]
        async fn touched_file_records_mtime_alias_then_quiet() {
            let mut case = case("touch.mcap", 0).await;
            // The candidate is observed from disk (real, non-deterministic mtime);
            // the ledger entry deliberately carries an OLD mtime so the file's real
            // mtime differs from it. Content (size + digest) is identical, so the
            // outcome is AlreadyInLedger and the real mtime is recorded as an alias.
            let mut entry = ledger_entry_matching(&case.obs, ts(900));
            entry.mtime = ts(500);
            let expected = with_mtime_alias(entry.clone(), case.obs.mtime);
            seed_ledger(&mut case.state, &case.file, entry);
            track(&mut case.state, &case.file, case.obs.clone());
            let file = case.file.clone();
            let base = case.obs.clone();
            let mut scanner = RuleScanner::from_state(case.state, Options::default());

            assert!(scanner
                .evaluate_candidates(ts(1010))
                .await
                .unwrap()
                .is_empty());
            assert_retired_with_ledger(&scanner, &file, vec![expected]);
            assert!(scanner.state.is_latest_ledger_entry(&base));
        }

        // Changed content at a DIFFERENT size is reported as a new version.
        #[tokio::test]
        async fn changed_content_different_size_reports_new_version() {
            let mut case = case("grow.mcap", 0).await;
            let prior = ledger_entry_matching(&case.obs, ts(900));
            seed_ledger(&mut case.state, &case.file, prior.clone());

            write_file(&case.file, b"bbbbbbbb").await;
            let changed = observation(&case.state, case.file.clone(), ts(1001)).await;
            let expected = stable_from_obs(
                &changed,
                &files::sha256(&case.file).await.unwrap(),
                ts(1001),
                ts(1011),
            );
            track(&mut case.state, &case.file, changed);
            let file = case.file.clone();
            let mut scanner = RuleScanner::from_state(case.state, Options::default());

            assert_eq!(
                scanner.evaluate_candidates(ts(1011)).await.unwrap(),
                vec![expected.clone()]
            );
            assert_retired_with_ledger(&scanner, &file, vec![prior, expected]);
        }

        // Changed content at the SAME size (different digest) is reported as a new
        // version.
        #[tokio::test]
        async fn changed_content_same_size_reports_new_version() {
            let mut case = case("same.mcap", 0).await;
            let prior = ledger_entry_matching(&case.obs, ts(900));
            seed_ledger(&mut case.state, &case.file, prior.clone());

            write_file(&case.file, b"bbbb").await;
            let changed = observation(&case.state, case.file.clone(), ts(1001)).await;
            assert_eq!(changed.size, case.obs.size);
            let expected = stable_from_obs(&changed, HASH_BBBB, ts(1001), ts(1011));
            track(&mut case.state, &case.file, changed);
            let file = case.file.clone();
            let mut scanner = RuleScanner::from_state(case.state, Options::default());

            assert_eq!(
                scanner.evaluate_candidates(ts(1011)).await.unwrap(),
                vec![expected.clone()]
            );
            assert_retired_with_ledger(&scanner, &file, vec![prior, expected]);
        }

        // A candidate that vanished mid-tick does not abort evaluation of the
        // others: the surviving stable candidate is still emitted and ledgered,
        // and the vanished one is dropped. Guards the data-loss regression where
        // a per-file failure aborted the whole loop.
        #[tokio::test]
        async fn vanished_candidate_does_not_abort_others() {
            let dir = test_dirs::temp("testing").unwrap();
            let gone = write(&dir, "gone.mcap", b"aaaa").await;
            let live = write(&dir, "live.mcap", b"aaaa").await;
            let mut state = RuleState::new(config("d", "r1", &glob_for(&dir), 10));
            let gone_obs = observation(&state, gone.clone(), ts(1000)).await;
            let live_obs = observation(&state, live.clone(), ts(1000)).await;
            let expected = stable_from_obs(&live_obs, HASH_AAAA, ts(1000), ts(1010));
            track(&mut state, &gone, gone_obs);
            track(&mut state, &live, live_obs);
            let mut scanner = RuleScanner::from_state(state, Options::default());

            // delete one candidate's file before the tick
            files::delete(&gone).await.unwrap();

            let emitted = scanner.evaluate_candidates(ts(1010)).await.unwrap();
            assert_eq!(emitted, vec![expected.clone()]);
            // the live file is retired + ledgered; the ledger and returned Vec
            // agree (exactly the emitted set is recorded).
            assert_retired_with_ledger(&scanner, &live, vec![expected]);
            // the vanished file is dropped and never ledgered.
            assert!(!scanner.state.candidates.contains_key(&gone));
            assert!(!scanner.state.ledger.contains_key(&gone));
        }

        // A candidate whose evaluation ERRORS (not merely Unstable) is skipped
        // for the tick without aborting its siblings, and — unlike an Unstable
        // drop — is LEFT tracked so a later tick can retry. This pins the
        // Err(err) => { warn!; continue } arm in evaluate_candidates: reverting
        // that `continue` to `return Err(err)` (the whole-tick data-loss
        // regression) would fail this test.
        //
        // The poisoned candidate is a DIRECTORY, not a regular file. This drives
        // the Err arm deterministically and root-safely: the stability window is
        // 0 so evaluation proceeds; `file.exists()` is true for a directory (so
        // it does NOT short-circuit to Unstable); `observe_file`/`metadata`
        // succeeds (directories have metadata); `is_metadata_stable` passes
        // because first_obs was observed from the same directory; then
        // `differs_from_previous` calls `files::sha256`, which opens the path and
        // reads it — reading a directory fails with EISDIR → ReadFileErr →
        // eval_candidate returns Err. No permissions trickery, so it holds even
        // when the suite runs as root.
        #[tokio::test]
        async fn erroring_candidate_is_skipped_without_aborting() {
            let dir = test_dirs::temp("testing").unwrap();
            let good = write(&dir, "good.mcap", b"aaaa").await;
            let mut state = RuleState::new(config("d", "r1", &glob_for(&dir), 0));
            let good_obs = observation(&state, good.clone(), ts(1000)).await;
            let expected = stable_from_obs(&good_obs, HASH_AAAA, ts(1000), ts(1010));

            // the poisoned candidate is a directory living at a *.mcap path.
            let poison = dir.file("poison.mcap");
            dirs::create(&Dir::new(poison.path().clone()))
                .await
                .unwrap();
            let poison_obs = observation(&state, poison.clone(), ts(1000)).await;

            track(&mut state, &good, good_obs);
            track(&mut state, &poison, poison_obs);
            let mut scanner = RuleScanner::from_state(state, Options::default());

            let emitted = scanner.evaluate_candidates(ts(1010)).await.unwrap();

            // (a) + (b): the loop did NOT abort — the good file is emitted and
            // ledgered exactly once.
            assert_eq!(emitted, vec![expected.clone()]);
            assert_retired_with_ledger(&scanner, &good, vec![expected]);

            // (c): the poisoned candidate REMAINS tracked (the Err arm continues
            // without removing it), never emitted and never ledgered. This is
            // what distinguishes an Err-skip from an Unstable-drop.
            assert!(scanner.state.candidates.contains_key(&poison));
            assert!(!scanner.state.ledger.contains_key(&poison));
        }

        // The emitted StableFile takes its deployment_id / file_rule_id and
        // first_observed_at from the FIRST (discovery) observation, not the
        // evaluation-time (LAST) observation, even when the config changed in
        // between. last_observed_at, by contrast, comes from the LAST observation
        // — so the two timestamps diverge here.
        #[tokio::test]
        async fn stable_file_takes_identity_from_first_observation() {
            let dir = test_dirs::temp("testing").unwrap();
            let file = write(&dir, "id.mcap", b"aaaa").await;

            // first observation
            let state1 = RuleState::new(config("d1", "rule1", &glob_for(&dir), 0));
            let first_obs = observation(&state1, file.clone(), ts(1000)).await;

            // swap config to deployment d2, rule rule2.
            let mut state2 = RuleState::new(config("d2", "rule2", &glob_for(&dir), 0));
            let expected = stable_from_obs(&first_obs, HASH_AAAA, ts(1000), ts(1010));
            track(&mut state2, &file, first_obs);
            let mut scanner = RuleScanner::from_state(state2, Options::default());

            let emitted = scanner.evaluate_candidates(ts(1010)).await.unwrap();

            // identity (deployment_id, file_rule_id, first_observed_at) comes
            // from the FIRST observation, not d2 / rule2; last_observed_at is
            // the eval ts. size / mtime / digest follow first_obs.
            assert_eq!(emitted, vec![expected]);
        }
    }

    // ============================== ACCESSORS ================================= //
    mod accessors {
        use super::*;

        // rule() exposes the active rule carried in the scanner's state.
        #[tokio::test]
        async fn rule_exposes_active_rule() {
            let dir = test_dirs::temp("testing").unwrap();
            let glob = glob_for(&dir);
            let scanner = scanner_new(&dir, 7, ts(1000)).await;
            assert_eq!(scanner.rule().id, "r1");
            assert_eq!(scanner.rule().source.glob, glob);
            assert_eq!(scanner.rule().source.stability_window_secs, 7);
        }

        // has_candidates() is false with no tracked candidates and true once a
        // changed file is promoted into the candidate set.
        #[tokio::test]
        async fn has_candidates_reflects_candidate_set() {
            let dir = test_dirs::temp("testing").unwrap();
            let file = write(&dir, "pre.mcap", b"aaaa").await;
            let mut scanner = scanner_new(&dir, 0, ts(1000)).await;
            assert!(!scanner.has_candidates());

            write_file(&file, b"bbbbbbbb").await;
            scanner.discover_candidates(ts(1001)).await.unwrap();
            assert!(scanner.has_candidates());
        }
    }

    // =============================== M9: LEDGER =============================== //
    mod ledger {
        use super::*;

        // Two distinct stable files yield a ledger count of two.
        #[tokio::test]
        async fn ledger_count_two_distinct() {
            let dir = test_dirs::temp("testing").unwrap();
            let file1 = write(&dir, "one.mcap", b"aaaa").await;
            let file2 = write(&dir, "two.mcap", b"aaaa").await;
            let mut state = RuleState::new(config("d", "r1", &glob_for(&dir), 10));
            let observation1 = observation(&state, file1.clone(), ts(1000)).await;
            let observation2 = observation(&state, file2.clone(), ts(1000)).await;
            track(&mut state, &file1, observation1);
            track(&mut state, &file2, observation2);
            let mut scanner = RuleScanner::from_state(state, Options::default());

            scanner.evaluate_candidates(ts(1010)).await.unwrap();
            assert_eq!(scanner.ledger_count(), 2);
        }
    }

    // Ledger pruning runs inside the periodic discovery pass, keyed off the
    // pass's glob set and the threshold supplied by the scanner.
    mod prune_ledger {
        use super::*;

        const LEDGER_PRUNE_THRESHOLD: usize = 4;

        // At/above the threshold, a discovery pass drops entries absent from
        // the glob set, keeps entries for still-globbed files, and does not
        // re-promote the (already reported, unchanged) live files.
        #[tokio::test]
        async fn discovery_prunes_stale_entries_at_threshold() {
            let dir = test_dirs::temp("testing").unwrap();
            let live_a = write(&dir, "a.mcap", b"aaaa").await;
            let live_b = write(&dir, "b.mcap", b"aaaa").await;
            let mut state = RuleState::new(config("d", "r1", &glob_for(&dir), 0));
            let obs_a = observation(&state, live_a.clone(), ts(1000)).await;
            let obs_b = observation(&state, live_b.clone(), ts(1000)).await;
            seed_ledger(&mut state, &live_a, ledger_entry_matching(&obs_a, ts(900)));
            seed_ledger(&mut state, &live_b, ledger_entry_matching(&obs_b, ts(900)));
            let stale = seed_stale(&mut state, &dir, LEDGER_PRUNE_THRESHOLD);
            let mut scanner = RuleScanner::from_state(
                state,
                Options {
                    prune_threshold: LEDGER_PRUNE_THRESHOLD,
                },
            );

            scanner.discover_candidates(ts(1001)).await.unwrap();

            assert_eq!(scanner.ledger_count(), 2);
            assert!(scanner.state.ledger.contains_key(&live_a));
            assert!(scanner.state.ledger.contains_key(&live_b));
            assert!(!scanner.state.ledger.contains_key(&stale[0]));
            assert!(scanner.state.candidates.is_empty());
        }

        // Below the threshold a discovery pass prunes nothing: stale entries
        // stay as reviewable audit history.
        #[tokio::test]
        async fn discovery_below_threshold_keeps_stale_entries() {
            let dir = test_dirs::temp("testing").unwrap();
            let live = write(&dir, "a.mcap", b"aaaa").await;
            let mut state = RuleState::new(config("d", "r1", &glob_for(&dir), 0));
            let obs = observation(&state, live.clone(), ts(1000)).await;
            seed_ledger(&mut state, &live, ledger_entry_matching(&obs, ts(900)));
            seed_stale(&mut state, &dir, LEDGER_PRUNE_THRESHOLD - 2);
            let mut scanner = RuleScanner::from_state(
                state,
                Options {
                    prune_threshold: LEDGER_PRUNE_THRESHOLD,
                },
            );

            scanner.discover_candidates(ts(1001)).await.unwrap();

            assert_eq!(scanner.ledger_count(), LEDGER_PRUNE_THRESHOLD - 1);
        }

        // The behavioral delta vs. existence-based pruning: a file that still
        // EXISTS but no longer matches the glob is pruned — while outside the
        // glob it can never be re-discovered, so its entry serves no dedup
        // purpose.
        #[tokio::test]
        async fn discovery_prunes_existing_but_unmatched_file() {
            let dir = test_dirs::temp("testing").unwrap();
            let unmatched = write(&dir, "keep.txt", b"aaaa").await;
            let mut state = RuleState::new(config("d", "r1", &glob_for(&dir), 0));
            seed_ledger(
                &mut state,
                &unmatched,
                stable_file(unmatched.clone(), ts(1000)),
            );
            seed_stale(&mut state, &dir, LEDGER_PRUNE_THRESHOLD);
            let mut scanner = RuleScanner::from_state(
                state,
                Options {
                    prune_threshold: LEDGER_PRUNE_THRESHOLD,
                },
            );

            scanner.discover_candidates(ts(1001)).await.unwrap();

            assert!(unmatched.exists());
            assert!(!scanner.state.ledger.contains_key(&unmatched));
            assert_eq!(scanner.ledger_count(), 0);
        }

        fn seed_stale(state: &mut RuleState, dir: &Dir, count: usize) -> Vec<File> {
            let mut files = Vec::with_capacity(count);
            for i in 0..count {
                let file = dir.file(&format!("gone{i}.mcap"));
                seed_ledger(state, &file, stable_file(file.clone(), ts(1000)));
                files.push(file);
            }
            files
        }
    }
}
