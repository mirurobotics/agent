// internal crates
use crate::data_uploads::scan::rule::tests::*;

mod stability_window {
    use super::*;

    #[tokio::test]
    async fn elapsed_at_boundary() {
        let case = case("w.mcap", 10).await;
        assert!(has_stability_window_elapsed(
            &case.state,
            &case.cand,
            ts(1010)
        ));
    }

    #[tokio::test]
    async fn not_elapsed_one_second_short() {
        let case = case("w.mcap", 10).await;
        assert!(!has_stability_window_elapsed(
            &case.state,
            &case.cand,
            ts(1009)
        ));
    }

    #[tokio::test]
    async fn window_zero_at_first_timestamp() {
        let case = case("w.mcap", 0).await;
        assert!(has_stability_window_elapsed(
            &case.state,
            &case.cand,
            ts(1000)
        ));
    }
}

mod is_metadata_stable {
    use super::*;

    // external crates
    use std::time::Duration;

    #[test]
    fn unchanged() {
        let file = File::new("/none/x.mcap");
        let base = bare_observation(file.clone());
        let cand = candidate(file, base.clone());
        assert!(is_metadata_stable(&cand, &base));
    }

    #[test]
    fn size_differs() {
        let file = File::new("/none/x.mcap");
        let base = bare_observation(file.clone());
        let cand = candidate(file, base.clone());
        let mut diff_size = base;
        diff_size.size = 5;
        assert!(!is_metadata_stable(&cand, &diff_size));
    }

    #[test]
    fn mtime_differs() {
        let file = File::new("/none/x.mcap");
        let base = bare_observation(file.clone());
        let cand = candidate(file, base.clone());
        let mut diff_mtime = base;
        diff_mtime.mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1);
        assert!(!is_metadata_stable(&cand, &diff_mtime));
    }
}

mod differs_from_previous {
    use super::*;

    #[tokio::test]
    async fn no_previous() {
        let case = case("s.mcap", 0).await;
        assert_stable(
            super::differs_from_previous(&case.state, &case.cand, &case.obs)
                .await
                .unwrap(),
        );
    }

    #[tokio::test]
    async fn previous_same_digest_dedup() {
        let mut case = case("s.mcap", 0).await;
        seed_ledger(
            &mut case.state,
            &case.file,
            prior_with_digest(case.file.clone(), HASH_AAAA),
        );
        assert_already_in_ledger(
            super::differs_from_previous(&case.state, &case.cand, &case.obs)
                .await
                .unwrap(),
        );
    }

    #[tokio::test]
    async fn previous_different_digest_reports_new_version() {
        let mut case = case("s.mcap", 0).await;
        seed_ledger(
            &mut case.state,
            &case.file,
            prior_with_digest(
                case.file.clone(),
                "sha256:0000000000000000000000000000000000000000000000000000000000000000",
            ),
        );
        assert_stable(
            super::differs_from_previous(&case.state, &case.cand, &case.obs)
                .await
                .unwrap(),
        );
    }

    // Same size + same digest as the latest ledger entry => already reported.
    #[tokio::test]
    async fn previous_same_size_dedup() {
        let mut case = case("s.mcap", 0).await;
        seed_ledger(
            &mut case.state,
            &case.file,
            stable_file(case.file.clone(), ts(900)),
        );
        assert_already_in_ledger(
            super::differs_from_previous(&case.state, &case.cand, &case.obs)
                .await
                .unwrap(),
        );
    }

    // Size no longer gates: a different-size prior with a different digest still
    // reports a new version (digest change decides).
    #[tokio::test]
    async fn previous_size_changed_reports_new_version() {
        let mut case = case("s.mcap", 0).await;
        let mut prev = prior_with_digest(
            case.file.clone(),
            "sha256:0000000000000000000000000000000000000000000000000000000000000000",
        );
        prev.size = 99;
        seed_ledger(&mut case.state, &case.file, prev);
        assert_stable(
            super::differs_from_previous(&case.state, &case.cand, &case.obs)
                .await
                .unwrap(),
        );
    }
}

mod determine_stability {
    use super::*;

    // external crates
    use std::time::Duration;

    // Metadata short-circuits are owned here; digest/ledger outcomes are covered
    // by differs_from_previous. Keep one happy-path wiring check.
    #[tokio::test]
    async fn short_circuits_on_size_change() {
        let case = case("s.mcap", 0).await;
        let mut changed = case.obs.clone();
        changed.size += 1;
        assert_unstable(
            super::determine_stability(&case.state, &case.cand, &changed)
                .await
                .unwrap(),
        );
    }

    #[tokio::test]
    async fn short_circuits_on_mtime_change() {
        let case = case("s.mcap", 0).await;
        let mut changed = case.obs.clone();
        changed.mtime += Duration::from_secs(1);
        assert_unstable(
            super::determine_stability(&case.state, &case.cand, &changed)
                .await
                .unwrap(),
        );
    }

    #[tokio::test]
    async fn no_previous_stable() {
        let case = case("s.mcap", 0).await;
        assert_stable(
            super::determine_stability(&case.state, &case.cand, &case.obs)
                .await
                .unwrap(),
        );
    }

    #[tokio::test]
    async fn previous_matching_digest_is_already_in_ledger() {
        let mut case = case("s.mcap", 0).await;
        seed_ledger(
            &mut case.state,
            &case.file,
            stable_file(case.file.clone(), ts(900)),
        );
        assert_already_in_ledger(
            super::determine_stability(&case.state, &case.cand, &case.obs)
                .await
                .unwrap(),
        );
    }

    #[tokio::test]
    async fn previous_different_digest_reports_new_version() {
        let mut case = case("s.mcap", 0).await;
        seed_ledger(
            &mut case.state,
            &case.file,
            prior_with_digest(
                case.file.clone(),
                "sha256:0000000000000000000000000000000000000000000000000000000000000000",
            ),
        );
        assert_stable(
            super::determine_stability(&case.state, &case.cand, &case.obs)
                .await
                .unwrap(),
        );
    }
}

fn prior_with_digest(file: File, digest: &str) -> StableFile {
    let mut prev = stable_file(file, ts(900));
    prev.digest = digest.to_string();
    prev
}

fn assert_stable(outcome: Outcome) {
    assert!(matches!(outcome, Outcome::Stable(sf) if sf.digest == HASH_AAAA));
}

fn assert_already_in_ledger(outcome: Outcome) {
    assert!(matches!(outcome, Outcome::AlreadyInLedger { .. }));
}

fn assert_unstable(outcome: Outcome) {
    assert!(matches!(outcome, Outcome::Unstable));
}
