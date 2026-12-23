// internal crates
use crate::data_uploads::scan::rule::tests::*;
use crate::filesys::dirs;

mod eval_candidate_fn {
    use super::*;

    // Before the window elapses, evaluation waits.
    #[tokio::test]
    async fn not_yet_elapsed_waits() {
        let case = case("wait.mcap", 10).await;
        let action = eval_candidate(&case.state, &case.cand, ts(1009))
            .await
            .unwrap();
        assert!(matches!(action, Outcome::WaitForStabilityWindow));
    }

    // A candidate whose file was deleted hits the Unstable (deleted) branch —
    // reachable directly but awkward through the actor.
    #[tokio::test]
    async fn deleted_file_is_unstable() {
        let case = case("gone.mcap", 10).await;
        files::delete(&case.file).await.unwrap();
        let action = eval_candidate(&case.state, &case.cand, ts(1010))
            .await
            .unwrap();
        assert!(matches!(action, Outcome::Unstable));
    }

    // A stable candidate produces a StableFile with the expected payload.
    #[tokio::test]
    async fn stable_payload_fields() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = write(&dir, "e.mcap", b"aaaa").await;
        let state = RuleState::new(config("dpl-1", "r1", &glob_for(&dir), 10));
        let obs = observation(&state, file.clone(), ts(1000)).await;
        let expected = stable_from_obs(&obs, HASH_AAAA, ts(1000), ts(1010));
        let cand = candidate(file, obs);

        let action = eval_candidate(&state, &cand, ts(1010)).await.unwrap();
        let Outcome::Stable(stable_file) = action else {
            panic!("expected Stable");
        };
        assert_eq!(stable_file, expected);
    }
}

#[path = "."]
mod eval_candidate_method {
    use super::*;

    #[path = "rule_unchanged_file_tests.rs"]
    mod unchanged_file;

    #[path = "rule_new_version_tests.rs"]
    mod new_version;

    // evaluate_candidates drops an Unstable (deleted) candidate: nothing
    // reported, the candidate removed, the ledger untouched.
    #[tokio::test]
    async fn evaluate_drops_unstable() {
        let mut case = case("drop.mcap", 10).await;
        track(&mut case.state, &case.file, case.obs.clone());
        files::delete(&case.file).await.unwrap();
        let file = case.file.clone();
        let mut scanner = RuleScanner::from_state(case.state, Options::default());

        assert!(scanner
            .evaluate_candidates(ts(1010))
            .await
            .unwrap()
            .is_empty());
        assert!(!scanner.state.candidates.contains_key(&file));
        assert!(scanner.state.ledger.is_empty());
    }

    // A candidate that vanished mid-tick does not abort evaluation of the
    // others: the surviving stable candidate is still emitted and ledgered,
    // and the vanished one is dropped. Guards the data-loss regression where
    // a per-file failure aborted the whole loop.
    #[tokio::test]
    async fn vanished_candidate_does_not_abort_others() {
        let dir = test_dirs::temp("testing").unwrap();
        let gone = write(&dir, "gone.mcap", b"aaaa").await;
        let live = write(&dir, "live.mcap", b"aaaa").await;
        let mut state = RuleState::new(config("d", "r1", &glob_for(&dir), 10));
        let gone_obs = observation(&state, gone.clone(), ts(1000)).await;
        let live_obs = observation(&state, live.clone(), ts(1000)).await;
        let expected = stable_from_obs(&live_obs, HASH_AAAA, ts(1000), ts(1010));
        track(&mut state, &gone, gone_obs);
        track(&mut state, &live, live_obs);
        let mut scanner = RuleScanner::from_state(state, Options::default());

        files::delete(&gone).await.unwrap();

        let emitted = scanner.evaluate_candidates(ts(1010)).await.unwrap();
        assert_eq!(emitted, vec![expected.clone()]);
        assert_retired_with_ledger(&scanner, &live, vec![expected]);
        assert!(!scanner.state.candidates.contains_key(&gone));
        assert!(!scanner.state.ledger.contains_key(&gone));
    }

    // A candidate whose evaluation ERRORS (not merely Unstable) is skipped
    // for the tick without aborting its siblings, and — unlike an Unstable
    // drop — is LEFT tracked so a later tick can retry. This pins the
    // Err(err) => { warn!; continue } arm in evaluate_candidates: reverting
    // that `continue` to `return Err(err)` (the whole-tick data-loss
    // regression) would fail this test.
    //
    // The poisoned candidate is a DIRECTORY, not a regular file. This drives
    // the Err arm deterministically and root-safely: the stability window is
    // 0 so evaluation proceeds; `file.exists()` is true for a directory (so
    // it does NOT short-circuit to Unstable); `observe_file`/`metadata`
    // succeeds (directories have metadata); `is_metadata_stable` passes
    // because first_obs was observed from the same directory; then
    // `differs_from_previous` calls `files::sha256`, which opens the path and
    // reads it — reading a directory fails with EISDIR → ReadFileErr →
    // eval_candidate returns Err. No permissions trickery, so it holds even
    // when the suite runs as root.
    #[tokio::test]
    async fn erroring_candidate_is_skipped_without_aborting() {
        let dir = test_dirs::temp("testing").unwrap();
        let good = write(&dir, "good.mcap", b"aaaa").await;
        let mut state = RuleState::new(config("d", "r1", &glob_for(&dir), 0));
        let good_obs = observation(&state, good.clone(), ts(1000)).await;
        let expected = stable_from_obs(&good_obs, HASH_AAAA, ts(1000), ts(1010));

        let poison = dir.file("poison.mcap");
        dirs::create(&Dir::new(poison.path().clone()))
            .await
            .unwrap();
        let poison_obs = observation(&state, poison.clone(), ts(1000)).await;

        track(&mut state, &good, good_obs);
        track(&mut state, &poison, poison_obs);
        let mut scanner = RuleScanner::from_state(state, Options::default());

        let emitted = scanner.evaluate_candidates(ts(1010)).await.unwrap();

        assert_eq!(emitted, vec![expected.clone()]);
        assert_retired_with_ledger(&scanner, &good, vec![expected]);

        assert!(
            scanner.state.candidates.contains_key(&poison),
            "a candidate whose evaluation fails should stay tracked"
        );
        assert!(!scanner.state.ledger.contains_key(&poison));
    }

    // The emitted StableFile takes its deployment_id / file_rule_id and
    // first_observed_at from the FIRST (discovery) observation, not the
    // evaluation-time (LAST) observation, even when the config changed in
    // between. last_observed_at, by contrast, comes from the LAST observation
    // — so the two timestamps diverge here.
    #[tokio::test]
    async fn stable_file_takes_identity_from_first_observation() {
        let dir = test_dirs::temp("testing").unwrap();
        let file = write(&dir, "id.mcap", b"aaaa").await;

        let state1 = RuleState::new(config("d1", "rule1", &glob_for(&dir), 0));
        let first_obs = observation(&state1, file.clone(), ts(1000)).await;

        let mut state2 = RuleState::new(config("d2", "rule2", &glob_for(&dir), 0));
        let expected = stable_from_obs(&first_obs, HASH_AAAA, ts(1000), ts(1010));
        track(&mut state2, &file, first_obs);
        let mut scanner = RuleScanner::from_state(state2, Options::default());

        let emitted = scanner.evaluate_candidates(ts(1010)).await.unwrap();

        assert_eq!(emitted, vec![expected]);
    }
}
