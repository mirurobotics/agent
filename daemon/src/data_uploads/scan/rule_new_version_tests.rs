// internal crates
use crate::data_uploads::scan::rule::tests::eval_candidate_method::*;

const HASH_BBBB: &str =
    "sha256:81cc5b17018674b401b42f35ba07bb79e211239c23bffe658da1577e3e646877";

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
