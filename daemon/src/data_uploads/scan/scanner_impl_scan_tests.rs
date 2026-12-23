// internal crates
use crate::data_uploads::scan::{rule::Options, scanner_impl::tests::*};

#[tokio::test]
async fn empty_set_scan_is_noop() {
    let clock = Clock::new(1000);
    let mut scanner = new_scanner(&clock);
    for _ in 0..5 {
        scan_once(&mut scanner).await;
    }
    assert_eq!(ledger_count(&scanner).await, 0);
}

#[tokio::test]
async fn scan_persists_snapshot() {
    let mut fxtr = persisted_rule(10).await;
    let file = write(&fxtr.dir, "candidate.mcap", b"aaaa").await;

    scan_once(&mut fxtr.scanner).await;

    let snapshot = read_snapshot(&fxtr.state_path).await;
    let state = snapshot.rules.get(DEFAULT_RULE_ID).unwrap();
    assert!(state.candidates.contains_key(&file));
}

#[tokio::test]
async fn deployed_rule_discovers_and_evaluates() {
    let (dir, clock, mut scanner) = single_rule(0).await;

    write(&dir, "new.mcap", b"aaa").await;

    scan_once(&mut scanner).await;
    assert_eq!(ledger_count(&scanner).await, 0);
    tick(&mut scanner, &clock, 1).await;
    assert_eq!(ledger_count(&scanner).await, 1);
}

// A non-deployed scanner keeps evaluating its existing candidate pool but does
// NOT discover new files. clear_rules drops the rule from `deployed` but
// leaves the scanner in place.
#[tokio::test]
async fn inactive_scanner_evaluates_but_does_not_discover() {
    let (dir, clock, mut scanner, sink) = single_rule_with_sink(10).await;

    write(&dir, "first.mcap", b"aaa").await;
    scan_once(&mut scanner).await;

    scanner.clear_rules().await.unwrap();
    write(&dir, "second.mcap", b"bbb").await;

    clock.advance(10);
    scan_once(&mut scanner).await;
    sink.assert_one_stable("first.mcap");
    assert!(!active_rule_ids(&scanner).await.contains(DEFAULT_RULE_ID));
}

// An inactive scanner with no remaining candidates is removed from the active
// rule set on the next scan (get_rules no longer reflects it).
#[tokio::test]
async fn inactive_empty_scanner_is_pruned() {
    let (_dir, _clock, mut scanner) = single_rule(0).await;
    assert_eq!(active_rule_ids(&scanner).await.len(), 1);

    scanner.clear_rules().await.unwrap();
    scan_once(&mut scanner).await;
    assert!(scanner.get_rules().await.unwrap().is_empty());
}

// Two distinct rules matching the same file do NOT share dedup state, so
// the summed ledger count is 2 (per-rule isolation).
#[tokio::test]
async fn distinct_rules_do_not_share_dedup() {
    let dir = test_dirs::temp("testing").unwrap();
    let glob = format!("{}/*.mcap", dir.path().display());

    let clock = Clock::new(1000);
    let (mut scanner, sink) = new_scanner_with_sink(&clock);
    let rules = vec![upload_rule("c1", &glob, 0), upload_rule("c2", &glob, 0)];
    deploy(&mut scanner, rules).await;
    write(&dir, "shared.mcap", b"sss").await;

    scan_once(&mut scanner).await;
    tick(&mut scanner, &clock, 1).await;
    assert_eq!(ledger_count(&scanner).await, 2);

    let delivered = sink.events();
    assert_eq!(delivered.len(), 2, "expected exactly two StableFiles");
    let rule_ids: BTreeSet<String> = delivered
        .iter()
        .map(|(stable_file, _)| stable_file.file_rule_id.clone())
        .collect();
    assert_eq!(
        rule_ids,
        BTreeSet::from(["c1".to_string(), "c2".to_string()])
    );
}

// A discovery error in one rule does not prevent a sibling rule from
// emitting its stable file.
#[tokio::test]
async fn scan_isolates_bad_glob_rule_from_emitting_sibling() {
    let clock = Clock::new(1000);
    let sink = RecordingSink::new();
    let mut scanner = ScannerImpl::new(ScannerArgs {
        now_fn: Arc::new(clock.now_fn()),
        sinks: vec![Arc::new(sink.clone())],
        snapshot_file: None,
    })
    .unwrap();

    let good_dir = test_dirs::temp("testing").unwrap();
    let good_glob = format!("{}/*.mcap", good_dir.path().display());
    let good_cfg = Config {
        deployment: deployment("d"),
        rule: upload_rule("r-good", &good_glob, 0),
    };
    let mut good = RuleScanner::from_state(RuleState::new(good_cfg), Options::default());
    write(&good_dir, "good.mcap", b"aaaa").await;
    good.discover_candidates(clock.now_fn()()).await.unwrap();

    let bad_cfg = Config {
        deployment: deployment("d"),
        rule: upload_rule("r-bad", "[", 0),
    };
    let bad = RuleScanner::from_state(RuleState::new(bad_cfg), Options::default());

    scanner.scanners.insert("good".to_string(), good);
    scanner.scanners.insert("bad".to_string(), bad);
    scanner.deployed.insert("good".to_string());
    scanner.deployed.insert("bad".to_string());

    clock.advance(1);
    scanner.scan().await.unwrap();

    let delivered = sink.events();
    assert_eq!(delivered.len(), 1, "only the good collection delivers");
    let stable_file = &delivered[0].0;
    assert_eq!(stable_name(stable_file), "good.mcap".to_string());
    assert_eq!(stable_file.file_rule_id, "r-good".to_string());
}
