// internal crates
use crate::data_uploads::scan::{
    rule::Options,
    scanner_impl::tests::*,
    state::{Candidate, Observation},
    state_fixtures::{bare_observation, stable_file, ts},
};

const LEDGER_PRUNE_THRESHOLD: usize = 1000;

// A scan tick prunes a deployed collection's over-threshold ledger via
// its discovery pass: glob-absent entries drop, the globbed file's
// entry survives.
#[tokio::test]
async fn scan_prunes_ledger_via_discovery() {
    let clock = StepClock::new(1000);
    let mut scanner = ScannerImpl::new(ScannerArgs {
        now_fn: Arc::new(clock.now_fn()),
        sinks: vec![Arc::new(RecordingSink::new())],
        snapshot_file: None,
    })
    .unwrap();

    let dir = test_dirs::temp("testing").unwrap();
    let live = write(&dir, "live.mcap", b"aaaa").await;
    let padded = padded_state(&dir, &live, 0);
    scanner.scanners.insert(
        DEFAULT_RULE_ID.to_string(),
        RuleScanner::from_state(
            padded.state,
            Options {
                prune_threshold: LEDGER_PRUNE_THRESHOLD,
            },
        ),
    );
    scanner.deployed.insert(DEFAULT_RULE_ID.to_string());

    scanner.scan().await.unwrap();

    let ledger = &scanner
        .scanners
        .get(DEFAULT_RULE_ID)
        .unwrap()
        .state()
        .ledger;
    assert_eq!(ledger.len(), 1);
    assert!(ledger.contains_key(&live));
    assert!(!ledger.contains_key(&padded.stale[0]));
}

// The prune result rides the scan pass's existing persist: after one
// tick the on-disk snapshot no longer holds the stale keys (there is
// no dedicated prune-persist path anymore).
#[tokio::test]
async fn scan_prune_is_persisted() {
    let dir = test_dirs::temp("testing").unwrap();
    let state_path = dir.file("scanner.json");
    let live = write(&dir, "live.mcap", b"aaaa").await;
    let padded = padded_state(&dir, &live, 0);
    let snapshot = ScannerSnapshot {
        rules: HashMap::from([(DEFAULT_RULE_ID.to_string(), padded.state)]),
        deployed: HashSet::from([DEFAULT_RULE_ID.to_string()]),
    };
    let mut snapshot_file = state_file(&state_path).await;
    snapshot_file.patch(snapshot).await.unwrap();

    let clock = StepClock::new(1000);
    let mut scanner = ScannerImpl::new(ScannerArgs {
        now_fn: Arc::new(clock.now_fn()),
        sinks: Vec::new(),
        snapshot_file: Some(snapshot_file),
    })
    .unwrap();
    scan_once(&mut scanner).await;

    let snapshot = read_snapshot(&state_path).await;
    let state = snapshot.rules.get(DEFAULT_RULE_ID).unwrap();
    assert_eq!(state.ledger.len(), 1);
    assert!(state.ledger.contains_key(&live));
    assert!(!state.ledger.contains_key(&padded.stale[0]));
}

// An undeployed collection is never glob-pruned: scan() runs discovery
// (and thus the prune) only for deployed collections. This asymmetry
// is deliberate — an undeployed collection just drains its candidates
// and is then removed wholesale, a stronger prune than the glob-set one.
#[tokio::test]
async fn undeployed_collection_is_not_pruned() {
    let clock = StepClock::new(1000);
    let mut scanner = ScannerImpl::new(ScannerArgs {
        now_fn: Arc::new(clock.now_fn()),
        sinks: vec![Arc::new(RecordingSink::new())],
        snapshot_file: None,
    })
    .unwrap();

    let dir = test_dirs::temp("testing").unwrap();
    let live = write(&dir, "live.mcap", b"aaaa").await;
    let mut padded = padded_state(&dir, &live, 10_000);
    let waiting = dir.file("waiting.mcap");
    padded.state.candidates.insert(
        waiting.clone(),
        Candidate {
            file: waiting.clone(),
            first_obs: Observation {
                file_rule_id: DEFAULT_RULE_ID.to_string(),
                ..bare_observation(waiting)
            },
        },
    );
    scanner.scanners.insert(
        DEFAULT_RULE_ID.to_string(),
        RuleScanner::from_state(
            padded.state,
            Options {
                prune_threshold: LEDGER_PRUNE_THRESHOLD,
            },
        ),
    );

    scanner.scan().await.unwrap();

    let ledger = &scanner
        .scanners
        .get(DEFAULT_RULE_ID)
        .unwrap()
        .state()
        .ledger;
    assert_eq!(ledger.len(), LEDGER_PRUNE_THRESHOLD + 1);
    assert!(ledger.contains_key(&padded.stale[0]));
}

struct PaddedState {
    state: RuleState,
    stale: Vec<File>,
}

fn padded_state(dir: &Dir, live: &File, window: i64) -> PaddedState {
    let mut state = RuleState::new(config("d", DEFAULT_RULE_ID, &mcap_glob(dir), window));
    state.ledger.insert(live.clone(), ledger_entry(live));
    let stale = seed_stale(&mut state, dir, LEDGER_PRUNE_THRESHOLD);
    PaddedState { state, stale }
}

fn seed_stale(state: &mut RuleState, dir: &Dir, count: usize) -> Vec<File> {
    let mut files = Vec::with_capacity(count);
    for i in 0..count {
        let file = dir.file(&format!("gone{i}.mcap"));
        state.ledger.insert(file.clone(), ledger_entry(&file));
        files.push(file);
    }
    files
}

fn ledger_entry(file: &File) -> Vec<StableFile> {
    vec![StableFile {
        file_rule_id: DEFAULT_RULE_ID.to_string(),
        ..stable_file(file.clone(), ts(900))
    }]
}
