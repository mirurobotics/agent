// internal crates
use crate::data_uploads::scan::scanner_impl::{tests::*, validate_rules};

mod clear_rules {
    use super::*;

    #[tokio::test]
    async fn clear_rules_on_empty_is_noop() {
        let clock = StepClock::new(1000);
        let mut scanner = new_scanner(&clock);
        scanner.clear_rules().await.unwrap();
        scan_once(&mut scanner).await;
        assert_eq!(ledger_count(&scanner).await, 0);
    }

    #[tokio::test]
    async fn clear_rules_persists_snapshot() {
        let mut fxtr = persisted_rule(0).await;
        let before = read_snapshot(&fxtr.state_path).await;
        assert!(before.deployed.contains(DEFAULT_RULE_ID));

        fxtr.scanner.clear_rules().await.unwrap();

        let after = read_snapshot(&fxtr.state_path).await;
        assert!(after.deployed.is_empty());
        assert!(after.rules.contains_key(DEFAULT_RULE_ID));
    }

    // clear_rules empties `deployed` but leaves scanners in place; a subsequent
    // scan still evaluates their remaining candidates. Here the candidate goes
    // stable while inactive (clear does not immediately drop the scanner or its
    // pool).
    #[tokio::test]
    async fn clear_rules_still_evaluates_remaining_candidates() {
        let mut fxtr = single_rule(0).await;
        write(&fxtr.dir, "drain.mcap", b"aaa").await;

        scan_once(&mut fxtr.scanner).await;
        fxtr.scanner.clear_rules().await.unwrap();

        assert_eq!(active_rule_ids(&fxtr.scanner).await.len(), 1);

        tick(&mut fxtr.scanner, &fxtr.clock, 1).await;
        fxtr.sink.assert_one_stable("drain.mcap");

        assert!(fxtr.scanner.get_rules().await.unwrap().is_empty());
    }

    // An inactive scanner whose candidate becomes Unstable (deleted) has no remaining
    // candidates and is pruned on the next scan (drain-then-prune).
    #[tokio::test]
    async fn clear_rules_drains_unstable_candidate_then_prunes() {
        let mut fxtr = single_rule(5).await;
        let file = write(&fxtr.dir, "drain.mcap", b"aaa").await;

        scan_once(&mut fxtr.scanner).await;
        fxtr.scanner.clear_rules().await.unwrap();
        assert_eq!(active_rule_ids(&fxtr.scanner).await.len(), 1);

        files::delete(&file).await.unwrap();
        fxtr.clock.advance(5);
        scan_once(&mut fxtr.scanner).await;
        assert!(fxtr.scanner.get_rules().await.unwrap().is_empty());
    }
}

mod validate_rules_fn {
    use super::*;
    use crate::data_uploads::scan::ScanErr;

    #[test]
    fn returns_ids() {
        let rules = vec![
            upload_rule("a", "/logs/*.log", 0),
            upload_rule("b", "/data/**/*.mcap", 0),
        ];
        let ids = validate_rules(&rules).unwrap();
        assert_eq!(ids, HashSet::from(["a".to_string(), "b".to_string()]));
    }

    #[test]
    fn empty() {
        assert!(validate_rules(&[]).unwrap().is_empty());
    }

    #[test]
    fn duplicate_id() {
        let rules = vec![
            upload_rule("a", "/logs/*.log", 0),
            upload_rule("a", "/data/*.mcap", 0),
        ];
        let err = validate_rules(&rules).unwrap_err();
        assert!(matches!(err, ScanErr::DuplicateFileRuleID(ref e) if e.file_rule_id == "a"));
    }

    #[test]
    fn invalid_glob() {
        let rules = vec![
            upload_rule("a", "/logs/*.log", 0),
            upload_rule("b", "/logs/[ab.log", 0),
        ];
        let err = validate_rules(&rules).unwrap_err();
        assert!(matches!(
            err,
            ScanErr::FileSysErr(crate::filesys::FileSysErr::InvalidGlobErr(_))
        ));
    }
}

mod update_rules {
    use super::*;

    // A rule set with two rules sharing one rule id is rejected whole, and
    // the previous rules leave the deployed set.
    #[tokio::test]
    async fn update_rules_duplicate_rule_id_deploys_nothing() {
        let clock = StepClock::new(1000);
        let mut scanner = new_scanner(&clock);

        deploy(&mut scanner, vec![upload_rule("r0", "/none/*.mcap", 0)]).await;
        let before = active_rule_ids(&scanner).await;

        let rules = vec![
            upload_rule("dup", "/a/*.mcap", 0),
            upload_rule("dup", "/b/*.mcap", 0),
        ];
        let err = scanner
            .update_rules(deployment("d"), rules)
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            crate::data_uploads::scan::ScanErr::DuplicateFileRuleID(_)
        ));

        assert_eq!(active_rule_ids(&scanner).await, before);
        scan_once(&mut scanner).await;
        assert_eq!(active_rule_ids(&scanner).await, BTreeSet::new());
    }

    // A rule set with one malformed glob is rejected whole: no rule from
    // it deploys, and the previous rules leave the deployed set and drain.
    #[tokio::test]
    async fn update_rules_invalid_glob_deploys_nothing() {
        let dir = test_dirs::temp("testing").unwrap();
        let glob = mcap_glob(&dir);
        let clock = StepClock::new(1000);
        let sink = RecordingSink::new();
        let mut scanner = new_scanner_with_sink(&clock, &sink);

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

    // Collection ids are no longer keys, so two rules may share one. Under the
    // old collection-keyed scanner this was a hard error; now both rules get
    // their own scanner.
    #[tokio::test]
    async fn update_rules_allows_shared_collection_id() {
        let clock = StepClock::new(1000);
        let mut scanner = new_scanner(&clock);

        let rules = vec![
            rule_in_collection("r1", "shared", "/a/*.mcap", 0),
            rule_in_collection("r2", "shared", "/b/*.mcap", 0),
        ];
        deploy(&mut scanner, rules).await;

        assert_eq!(
            active_rule_ids(&scanner).await,
            BTreeSet::from(["r1".to_string(), "r2".to_string()])
        );
        assert_eq!(
            collection_ids(&scanner.get_rules().await.unwrap()),
            BTreeSet::from(["shared".to_string()])
        );
    }

    // Pushing a new rule id creates an active scanner reflected in get_rules.
    #[tokio::test]
    async fn update_rules_creates_scanner() {
        let clock = StepClock::new(1000);
        let mut scanner = new_scanner(&clock);
        let rule = upload_rule(DEFAULT_RULE_ID, "/none/*.mcap", 0);
        deploy(&mut scanner, vec![rule]).await;
        assert_eq!(
            active_rule_ids(&scanner).await,
            BTreeSet::from([DEFAULT_RULE_ID.to_string()])
        );
        assert_eq!(
            rule_ids(&scanner.get_rules().await.unwrap()),
            BTreeSet::from(["r".to_string()])
        );
    }

    // A retention-only rule (no upload block) still gets a scanner: its glob
    // must be walked so the retention engine has files to act on. Unreachable
    // with the v0.4 wire adapter (which always produces an upload block), but
    // the pipeline must be capable of it ahead of the v0.5 wire flip.
    #[tokio::test]
    async fn update_rules_scans_rule_without_upload() {
        let clock = StepClock::new(1000);
        let mut scanner = new_scanner(&clock);

        deploy(
            &mut scanner,
            vec![retention_only_rule(DEFAULT_RULE_ID, "/none/*.mcap", 0)],
        )
        .await;

        assert_eq!(
            active_rule_ids(&scanner).await,
            BTreeSet::from([DEFAULT_RULE_ID.to_string()])
        );
        let rules = scanner.get_rules().await.unwrap();
        assert_eq!(rules.len(), 1);
        assert!(rules[0].upload.is_none());
    }

    #[tokio::test]
    async fn update_rules_persists_snapshot() {
        let dir = test_dirs::temp("testing").unwrap();
        let state_path = dir.file("scanner.json");
        let clock = StepClock::new(1000);
        let mut scanner = new_persisted(&clock, &state_path).await;
        assert_eq!(read_snapshot(&state_path).await, ScannerSnapshot::default());

        let rule = upload_rule(DEFAULT_RULE_ID, "/none/*.mcap", 0);
        deploy(&mut scanner, vec![rule]).await;

        let snapshot = read_snapshot(&state_path).await;
        assert!(snapshot.deployed.contains(DEFAULT_RULE_ID));
        assert!(snapshot.rules.contains_key(DEFAULT_RULE_ID));
    }
}
