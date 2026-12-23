// internal crates
use crate::data_uploads::scan::rule::tests::evaluation::*;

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
    let mut scanner = scanner_new(&dir, 0, ts(1000)).await;

    let file = write(&dir, "new.mcap", b"aaaa").await;
    scanner.discover_candidates(ts(1001)).await.unwrap();
    let first = scanner.evaluate_candidates(ts(1001)).await.unwrap();
    assert_eq!(first.len(), 1);
    assert_retired_with_ledger(&scanner, &file, first.clone());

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

fn with_mtime_alias(mut entry: StableFile, mtime: SystemTime) -> StableFile {
    entry.mtime_aliases.push(DateTime::<Utc>::from(mtime));
    entry
}
