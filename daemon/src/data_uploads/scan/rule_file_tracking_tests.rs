// internal crates
use crate::data_uploads::scan::rule::tests::*;

mod construction {
    use super::*;

    #[tokio::test]
    async fn new_snapshots_present_file_as_preexisting() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = write(&dir, "a.mcap", b"aaaa").await;
        let cfg = config("d", "r1", &glob_for(&dir), 10);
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
        let cfg = config("d", "r1", &glob_for(&dir), 0);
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
        let mut state = RuleState::new(config("d", "r1", &glob_for(&dir), 0));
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
        let glob = glob_for(&dir);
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

mod find_previous_stable_file {
    use super::*;

    #[test]
    fn absent() {
        let file = File::new("/none/s.mcap");
        let state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));
        let cand = candidate(file.clone(), bare_observation(file));
        assert_eq!(super::find_previous_stable_file(&state, &cand), None);
    }

    #[test]
    fn returns_last_ledger_entry() {
        let file = File::new("/none/s.mcap");
        let mut state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));
        let first = stable_file(file.clone(), ts(900));
        let last = stable_file(file.clone(), ts(1000));
        state.ledger.insert(file.clone(), vec![first, last.clone()]);
        let cand = candidate(file.clone(), bare_observation(file));
        assert_eq!(super::find_previous_stable_file(&state, &cand), Some(&last));
    }
}

mod ledger {
    use super::*;

    // Two distinct stable files yield a ledger count of two.
    #[tokio::test]
    async fn ledger_count_two_distinct() {
        let dir = test_dirs::temp("testing").unwrap();
        let file1 = write(&dir, "one.mcap", b"aaaa").await;
        let file2 = write(&dir, "two.mcap", b"aaaa").await;
        let mut state = RuleState::new(config("d", "r1", &glob_for(&dir), 10));
        let observation1 = observation(&state, file1.clone(), ts(1000)).await;
        let observation2 = observation(&state, file2.clone(), ts(1000)).await;
        track(&mut state, &file1, observation1);
        track(&mut state, &file2, observation2);
        let mut scanner = RuleScanner::from_state(state, Options::default());

        scanner.evaluate_candidates(ts(1010)).await.unwrap();
        assert_eq!(scanner.ledger_count(), 2);
    }
}

// Ledger pruning runs inside the periodic discovery pass, keyed off the
// pass's glob set and the threshold supplied by the scanner.
mod prune_ledger {
    use super::*;

    const LEDGER_PRUNE_THRESHOLD: usize = 4;

    // At/above the threshold, a discovery pass drops entries absent from
    // the glob set, keeps entries for still-globbed files, and does not
    // re-promote the (already reported, unchanged) live files.
    #[tokio::test]
    async fn discovery_prunes_stale_entries_at_threshold() {
        let dir = test_dirs::temp("testing").unwrap();
        let live_a = write(&dir, "a.mcap", b"aaaa").await;
        let live_b = write(&dir, "b.mcap", b"aaaa").await;
        let mut state = RuleState::new(config("d", "r1", &glob_for(&dir), 0));
        let obs_a = observation(&state, live_a.clone(), ts(1000)).await;
        let obs_b = observation(&state, live_b.clone(), ts(1000)).await;
        seed_ledger(&mut state, &live_a, ledger_entry_matching(&obs_a, ts(900)));
        seed_ledger(&mut state, &live_b, ledger_entry_matching(&obs_b, ts(900)));
        let stale = seed_stale(&mut state, &dir, LEDGER_PRUNE_THRESHOLD);
        let mut scanner = RuleScanner::from_state(
            state,
            Options {
                prune_threshold: LEDGER_PRUNE_THRESHOLD,
            },
        );

        scanner.discover_candidates(ts(1001)).await.unwrap();

        assert_eq!(scanner.ledger_count(), 2);
        assert!(scanner.state.ledger.contains_key(&live_a));
        assert!(scanner.state.ledger.contains_key(&live_b));
        assert!(!scanner.state.ledger.contains_key(&stale[0]));
        assert!(scanner.state.candidates.is_empty());
    }

    // Below the threshold a discovery pass prunes nothing: stale entries
    // stay as reviewable audit history.
    #[tokio::test]
    async fn discovery_below_threshold_keeps_stale_entries() {
        let dir = test_dirs::temp("testing").unwrap();
        let live = write(&dir, "a.mcap", b"aaaa").await;
        let mut state = RuleState::new(config("d", "r1", &glob_for(&dir), 0));
        let obs = observation(&state, live.clone(), ts(1000)).await;
        seed_ledger(&mut state, &live, ledger_entry_matching(&obs, ts(900)));
        seed_stale(&mut state, &dir, LEDGER_PRUNE_THRESHOLD - 2);
        let mut scanner = RuleScanner::from_state(
            state,
            Options {
                prune_threshold: LEDGER_PRUNE_THRESHOLD,
            },
        );

        scanner.discover_candidates(ts(1001)).await.unwrap();

        assert_eq!(scanner.ledger_count(), LEDGER_PRUNE_THRESHOLD - 1);
    }

    // The behavioral delta vs. existence-based pruning: a file that still
    // EXISTS but no longer matches the glob is pruned — while outside the
    // glob it can never be re-discovered, so its entry serves no dedup
    // purpose.
    #[tokio::test]
    async fn discovery_prunes_existing_but_unmatched_file() {
        let dir = test_dirs::temp("testing").unwrap();
        let unmatched = write(&dir, "keep.txt", b"aaaa").await;
        let mut state = RuleState::new(config("d", "r1", &glob_for(&dir), 0));
        seed_ledger(
            &mut state,
            &unmatched,
            stable_file(unmatched.clone(), ts(1000)),
        );
        seed_stale(&mut state, &dir, LEDGER_PRUNE_THRESHOLD);
        let mut scanner = RuleScanner::from_state(
            state,
            Options {
                prune_threshold: LEDGER_PRUNE_THRESHOLD,
            },
        );

        scanner.discover_candidates(ts(1001)).await.unwrap();

        assert!(unmatched.exists());
        assert!(!scanner.state.ledger.contains_key(&unmatched));
        assert_eq!(scanner.ledger_count(), 0);
    }

    fn seed_stale(state: &mut RuleState, dir: &Dir, count: usize) -> Vec<File> {
        let mut files = Vec::with_capacity(count);
        for i in 0..count {
            let file = dir.file(&format!("gone{i}.mcap"));
            seed_ledger(state, &file, stable_file(file.clone(), ts(1000)));
            files.push(file);
        }
        files
    }
}
