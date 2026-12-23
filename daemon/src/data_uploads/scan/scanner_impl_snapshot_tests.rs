// internal crates
use crate::data_uploads::scan::scanner_impl::tests::*;
use crate::filesys::dirs;
use crate::test_utils::filesys::files as test_files;

mod construction {
    use super::*;

    #[tokio::test]
    async fn missing_state_file_starts_fresh() {
        let mut fxtr = persisted_rule(0).await;
        write(&fxtr.dir, "a.mcap", b"aaaa").await;
        scan_once(&mut fxtr.scanner).await;
        tick(&mut fxtr.scanner, &fxtr.clock, 1).await;
        assert_eq!(ledger_count(&fxtr.scanner).await, 1);

        assert!(fxtr.state_path.exists());
        let snapshot = read_snapshot(&fxtr.state_path).await;
        assert!(snapshot.rules.contains_key(DEFAULT_RULE_ID));
    }

    #[tokio::test]
    async fn corrupt_state_file_starts_fresh() {
        let dir = test_dirs::temp("testing").unwrap();
        let state_path = dir.file("scanner.json");
        test_files::seed(&state_path, "not json").await;

        let clock = Clock::new(1000);
        let mut scanner = new_persisted(&clock, &state_path).await;
        let rule = upload_rule(DEFAULT_RULE_ID, &mcap_glob(&dir), 0);
        deploy(&mut scanner, vec![rule]).await;
        write(&dir, "a.mcap", b"aaaa").await;
        scan_once(&mut scanner).await;
        tick(&mut scanner, &clock, 1).await;
        assert_eq!(ledger_count(&scanner).await, 1);

        let snapshot = read_snapshot(&state_path).await;
        let state = snapshot.rules.get(DEFAULT_RULE_ID).unwrap();
        assert_eq!(state.ledger.len(), 1);
    }

    // Reading the old `collections` field as `rules` would give one rule another's ledger.
    #[tokio::test]
    async fn stale_collection_keyed_state_file_starts_fresh() {
        let dir = test_dirs::temp("testing").unwrap();
        let state_path = dir.file("scanner.json");
        test_files::seed(
            &state_path,
            r#"{"collections":{"coll-1":{"cfg":{"deployment":{},"rule":{}},
                   "preexisting":{},"candidates":{},"ledger":{}}},
                   "deployed":["coll-1"]}"#,
        )
        .await;

        let clock = Clock::new(1000);
        let mut scanner = new_persisted(&clock, &state_path).await;

        assert!(scanner.get_rules().await.unwrap().is_empty());

        let rule = upload_rule(DEFAULT_RULE_ID, &mcap_glob(&dir), 0);
        deploy(&mut scanner, vec![rule]).await;
        write(&dir, "a.mcap", b"aaaa").await;
        scan_once(&mut scanner).await;
        tick(&mut scanner, &clock, 1).await;

        let snapshot = read_snapshot(&state_path).await;
        assert!(snapshot.rules.contains_key(DEFAULT_RULE_ID));
    }

    #[tokio::test]
    async fn existing_state_file_restores_scanner() {
        let dir = test_dirs::temp("testing").unwrap();
        let state_path = dir.file("scanner.json");
        let rule_state = RuleState::new(Config {
            deployment: deployment("d"),
            rule: upload_rule(DEFAULT_RULE_ID, "/none/*.mcap", 0),
        });
        let expected = ScannerSnapshot {
            rules: HashMap::from([(DEFAULT_RULE_ID.to_string(), rule_state)]),
            deployed: HashSet::from([DEFAULT_RULE_ID.to_string()]),
        };
        let mut snapshot_file = state_file(&state_path).await;
        snapshot_file.patch(expected.clone()).await.unwrap();

        let scanner = ScannerImpl::new(ScannerArgs {
            snapshot_file: Some(snapshot_file),
            sinks: vec![Arc::new(RecordingSink::new())],
            ..ScannerArgs::default()
        })
        .unwrap();

        assert_eq!(scanner.deployed, expected.deployed);
        assert_eq!(
            scanner.scanners.get(DEFAULT_RULE_ID).unwrap().state(),
            expected.rules.get(DEFAULT_RULE_ID).unwrap()
        );
    }
}

mod load_snapshot {
    use super::*;

    #[tokio::test]
    async fn loads_existing_snapshot() {
        let dir = test_dirs::temp("testing").unwrap();
        let state_path = dir.file("scanner.json");
        let config = Config {
            deployment: deployment("d"),
            rule: upload_rule(DEFAULT_RULE_ID, "/none/*.mcap", 0),
        };
        let expected = ScannerSnapshot {
            rules: HashMap::from([(DEFAULT_RULE_ID.to_string(), RuleState::new(config))]),
            deployed: HashSet::from([DEFAULT_RULE_ID.to_string()]),
        };
        let mut snapshot_file = state_file(&state_path).await;
        snapshot_file.patch(expected.clone()).await.unwrap();

        let loaded = ScannerImpl::load_snapshot(&Some(snapshot_file));

        assert_eq!(loaded, expected);
    }
}

mod persist_snapshot {
    use super::*;

    // internal crates
    use crate::data_uploads::scan::rule::Options;

    #[tokio::test]
    async fn writes_current_snapshot() {
        let dir = test_dirs::temp("testing").unwrap();
        let state_path = dir.file("scanner.json");
        let clock = Clock::new(1000);
        let config = Config {
            deployment: deployment("d"),
            rule: upload_rule(DEFAULT_RULE_ID, "/none/*.mcap", 0),
        };
        let rule_state = RuleState::new(config);
        let expected = ScannerSnapshot {
            rules: HashMap::from([(DEFAULT_RULE_ID.to_string(), rule_state.clone())]),
            deployed: HashSet::from([DEFAULT_RULE_ID.to_string()]),
        };
        let mut scanner = ScannerImpl::new(ScannerArgs {
            now_fn: Arc::new(clock.now_fn()),
            sinks: vec![Arc::new(RecordingSink::new())],
            snapshot_file: Some(state_file(&state_path).await),
        })
        .unwrap();
        scanner.scanners.insert(
            DEFAULT_RULE_ID.to_string(),
            RuleScanner::from_state(rule_state, Options::default()),
        );
        scanner.deployed.insert(DEFAULT_RULE_ID.to_string());

        scanner.persist_snapshot().await;

        assert_eq!(read_snapshot(&state_path).await, expected);
    }

    #[tokio::test]
    async fn write_failure_is_swallowed() {
        let dir = test_dirs::temp("testing").unwrap();
        let state_path = dir.file("scanner.json");
        let rule_state = RuleState::new(Config {
            deployment: deployment("d"),
            rule: upload_rule(DEFAULT_RULE_ID, "/none/*.mcap", 0),
        });
        let mut scanner = ScannerImpl::new(ScannerArgs {
            snapshot_file: Some(state_file(&state_path).await),
            sinks: vec![Arc::new(RecordingSink::new())],
            ..ScannerArgs::default()
        })
        .unwrap();
        scanner.scanners.insert(
            DEFAULT_RULE_ID.to_string(),
            RuleScanner::from_state(rule_state, Options::default()),
        );
        scanner.deployed.insert(DEFAULT_RULE_ID.to_string());

        files::delete(&state_path).await.unwrap();
        dirs::create(&Dir::new(state_path.path().clone()))
            .await
            .unwrap();

        scanner.persist_snapshot().await;

        let cached = scanner.snapshot_file.as_ref().unwrap().read();
        assert_eq!(cached.as_ref(), &ScannerSnapshot::default());
        assert!(scanner.scanners.contains_key(DEFAULT_RULE_ID));
        assert!(scanner.deployed.contains(DEFAULT_RULE_ID));
    }
}
