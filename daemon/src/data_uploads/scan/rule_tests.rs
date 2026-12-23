// standard crates
use std::time::SystemTime;

// internal crates
use crate::data_uploads::scan::{
    rule::*,
    state::{Candidate, Observation, RuleState, StableFile},
    state_fixtures::*,
};
use crate::filesys::{Dir, PathExt, WriteOptions};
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

fn glob_for(dir: &Dir) -> String {
    format!("{}/*.mcap", dir.path().display())
}
