// internal crates
use crate::data_uploads::scan::rule::tests::*;

mod construction {
    use super::*;

    #[tokio::test]
    async fn new_snapshots_present_file_as_preexisting() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = write(&dir, "a.mcap", b"aaaa").await;
        let cfg = config("d", "r1", &mcap_glob(&dir), 10);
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
        let cfg = config("d", "r1", &mcap_glob(&dir), 0);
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
        assert_eq!(
            scanner.state.candidates[&file].first_obs.timestamp,
            ts(1001)
        );
    }

    // A file whose on-disk size+mtime match the latest ledger entry is skipped
    // at discovery (already reported, untouched).
    #[tokio::test]
    async fn discovery_skips_latest_ledger_entry() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = write(&dir, "led.mcap", b"aaaa").await;
        let mut state = RuleState::new(config("d", "r1", &mcap_glob(&dir), 0));
        let obs = observation(&state, file.clone(), ts(1000)).await;
        seed_ledger(&mut state, &file, ledger_entry_matching(&obs, ts(900)));
        let mut scanner = RuleScanner::from_state(state, Options::default());

        scanner.discover_candidates(ts(1001)).await.unwrap();
        assert!(scanner.state.candidates.is_empty());
    }
}

mod accessors {
    use super::*;

    // rule() exposes the active rule carried in the scanner's state.
    #[tokio::test]
    async fn rule_exposes_active_rule() {
        let dir = test_dirs::temp("testing").unwrap();
        let glob = mcap_glob(&dir);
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

async fn state_with_preexisting(cfg: Config, file: File, now: DateTime<Utc>) -> RuleState {
    let mut state = RuleState::new(cfg);
    let obs = observation(&state, file.clone(), now).await;
    state.preexisting.insert(file, obs);
    state
}
