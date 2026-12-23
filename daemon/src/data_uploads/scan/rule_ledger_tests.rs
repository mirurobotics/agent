// internal crates
use crate::data_uploads::scan::rule::tests::*;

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

mod ledger_count {
    use super::*;

    // Two distinct stable files yield a ledger count of two.
    #[tokio::test]
    async fn ledger_count_two_distinct() {
        let dir = test_dirs::temp("testing").unwrap();
        let file1 = write(&dir, "one.mcap", b"aaaa").await;
        let file2 = write(&dir, "two.mcap", b"aaaa").await;
        let mut state = RuleState::new(config("d", "r1", &mcap_glob(&dir), 10));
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
        let mut state = RuleState::new(config("d", "r1", &mcap_glob(&dir), 0));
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
        let mut state = RuleState::new(config("d", "r1", &mcap_glob(&dir), 0));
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
        let mut state = RuleState::new(config("d", "r1", &mcap_glob(&dir), 0));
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
