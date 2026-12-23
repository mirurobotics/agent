// internal crates
use crate::data_uploads::scan::scanner_impl::tests::update_rules::*;

// Re-pushing the SAME rule id keeps the existing scanner and its ledger
// (no re-report of an already-reported file) while refreshing the
// deployment stamped onto subsequent stable files. A rule's content is
// immutable per id, so the deployment is all a re-push can change.
#[tokio::test]
async fn update_rules_refreshes_deployment_carrying_state() {
    let dir = test_dirs::temp("testing").unwrap();
    let glob = format!("{}/*.mcap", dir.path().display());

    let clock = Clock::new(1000);
    let (mut scanner, sink) = new_scanner_with_sink(&clock);
    deploy(&mut scanner, vec![upload_rule(DEFAULT_RULE_ID, &glob, 0)]).await;

    write(&dir, "carry.mcap", b"ccc").await;
    scan_once(&mut scanner).await;
    tick(&mut scanner, &clock, 1).await;
    assert_eq!(ledger_count(&scanner).await, 1);
    let delivered_before = sink.count();

    let same_rule = vec![upload_rule(DEFAULT_RULE_ID, &glob, 0)];
    scanner
        .update_rules(deployment("d2"), same_rule)
        .await
        .unwrap();

    tick(&mut scanner, &clock, 1).await;
    assert_eq!(ledger_count(&scanner).await, 1);
    assert_eq!(
        sink.count(),
        delivered_before,
        "carried dedup state must not re-deliver the already-reported file"
    );
    assert_eq!(scanner.get_rules().await.unwrap().len(), 1);

    write(&dir, "after.mcap", b"aaa").await;
    scan_once(&mut scanner).await;
    tick(&mut scanner, &clock, 1).await;
    let (file, _) = sink.events().last().unwrap().clone();
    assert_eq!(stable_name(&file), "after.mcap");
    assert_eq!(file.deployment_id, "d2");
}

// The deployed set is replaced on each update_rules: after [A,B] then [C], only C
// discovers; A and B drain-and-prune on subsequent scans.
#[tokio::test]
async fn update_rules_replaces_deployed_set() {
    let clock = Clock::new(1000);
    let mut scanner = new_scanner(&clock);

    let rules = vec![
        upload_rule("a", "/none/*.mcap", 0),
        upload_rule("b", "/none/*.mcap", 0),
    ];
    deploy(&mut scanner, rules).await;

    deploy(&mut scanner, vec![upload_rule("c", "/none/*.mcap", 0)]).await;

    scan_once(&mut scanner).await;
    assert_eq!(
        active_rule_ids(&scanner).await,
        BTreeSet::from(["c".to_string()])
    );
}

// Replacing rule A with rule B keeps A's scanner alive long enough to
// drain its existing candidates, while only B discovers newly added files.
#[tokio::test]
async fn update_rules_keeps_old_scanner_until_drained() {
    let dir = test_dirs::temp("testing").unwrap();
    let glob = format!("{}/*.mcap", dir.path().display());
    let clock = Clock::new(1000);
    let (mut scanner, sink) = new_scanner_with_sink(&clock);

    deploy(&mut scanner, vec![upload_rule("legacy-rule", &glob, 10)]).await;
    write(&dir, "legacy.mcap", b"legacy").await;
    scan_once(&mut scanner).await;

    deploy(&mut scanner, vec![upload_rule("current-rule", &glob, 10)]).await;
    assert_eq!(
        active_rule_ids(&scanner).await,
        BTreeSet::from(["current-rule".to_string(), "legacy-rule".to_string()])
    );

    write(&dir, "current.mcap", b"current").await;
    scan_once(&mut scanner).await;
    tick(&mut scanner, &clock, 10).await;

    let delivered: BTreeSet<(String, String)> = sink
        .events()
        .iter()
        .map(|(stable, _)| (stable.file_rule_id.clone(), stable_name(stable)))
        .collect();
    let event1 = ("current-rule".to_string(), "current.mcap".to_string());
    let event2 = ("legacy-rule".to_string(), "legacy.mcap".to_string());
    assert_eq!(delivered, BTreeSet::from([event1, event2]));
    assert_eq!(
        active_rule_ids(&scanner).await,
        BTreeSet::from(["current-rule".to_string()])
    );
}

// A rule set with one malformed glob is rejected whole: no rule from
// it deploys, and the previous rules leave the deployed set and drain.
#[tokio::test]
async fn update_rules_invalid_glob_deploys_nothing() {
    let dir = test_dirs::temp("testing").unwrap();
    let glob = mcap_glob(&dir);
    let clock = Clock::new(1000);
    let (mut scanner, sink) = new_scanner_with_sink(&clock);

    deploy(&mut scanner, vec![upload_rule("old", &glob, 0)]).await;

    let rules = vec![
        upload_rule("new", &glob, 0),
        upload_rule("bad", "/logs/[ab.log", 0),
    ];
    let err = scanner
        .update_rules(deployment("d2"), rules)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        crate::data_uploads::scan::ScanErr::FileSysErr(
            crate::filesys::FileSysErr::InvalidGlobErr(_)
        )
    ));

    scan_once(&mut scanner).await;
    assert_eq!(active_rule_ids(&scanner).await, BTreeSet::new());

    write(&dir, "a.mcap", b"aaa").await;
    scan_once(&mut scanner).await;
    tick(&mut scanner, &clock, 1).await;
    assert_eq!(sink.events(), vec![]);
}

// A re-push of the same rule must NOT swallow files that appeared since
// the last scan tick. update_rules runs on every sync success; if it
// re-snapshotted preexisting (as it once did), a file appearing in the
// window between a scan tick and a sync would be classified preexisting
// and silently never uploaded.
#[tokio::test]
async fn update_rules_repush_does_not_swallow_new_files() {
    let (dir, clock, mut scanner) = single_rule(0).await;
    let glob = format!("{}/*.mcap", dir.path().display());

    write(&dir, "late.mcap", b"aaa").await;

    deploy(&mut scanner, vec![upload_rule(DEFAULT_RULE_ID, &glob, 0)]).await;

    scan_once(&mut scanner).await;
    tick(&mut scanner, &clock, 100).await;
    assert_eq!(ledger_count(&scanner).await, 1);
}
