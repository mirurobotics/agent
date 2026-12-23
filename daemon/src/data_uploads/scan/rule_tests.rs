// standard crates
use std::time::SystemTime;

// internal crates
use crate::data_uploads::scan::{
    rule::*,
    state::{Candidate, Config, Observation, RuleState, StableFile},
};
use crate::filesys::{Dir, PathExt, WriteOptions};
use crate::models::{Deployment, FileRule, FileRuleSource, FileRuleUpload};
use crate::test_utils::filesys::{dirs as test_dirs, dirs::TempDir};

#[path = "rule_evaluation_tests.rs"]
mod evaluation;

#[path = "rule_stability_tests.rs"]
mod stability;

#[path = "rule_ledger_tests.rs"]
mod ledger;

#[path = "rule_file_tracking_tests.rs"]
mod file_tracking;

// ================================ FIXTURES =================================== //
const HASH_AAAA: &str = "sha256:61be55a8e2f6b4e172338bddf184d6dbee29c98853e0a0485ecee7f27b9af0b4";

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
