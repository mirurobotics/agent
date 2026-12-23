// internal crates
use crate::data_uploads::scan::scanner_impl::tests::*;

mod clear_rules {
    use super::*;

    #[tokio::test]
    async fn clear_rules_on_empty_is_noop() {
        let clock = Clock::new(1000);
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
        let (dir, clock, mut scanner, sink) = single_rule_with_sink(0).await;
        write(&dir, "drain.mcap", b"aaa").await;

        scan_once(&mut scanner).await;
        scanner.clear_rules().await.unwrap();

        assert_eq!(active_rule_ids(&scanner).await.len(), 1);

        tick(&mut scanner, &clock, 1).await;
        sink.assert_one_stable("drain.mcap");

        assert!(scanner.get_rules().await.unwrap().is_empty());
    }

    // An inactive scanner whose candidate becomes Unstable (deleted) has no remaining
    // candidates and is pruned on the next scan (drain-then-prune).
    #[tokio::test]
    async fn clear_rules_drains_unstable_candidate_then_prunes() {
        let (dir, clock, mut scanner) = single_rule(5).await;
        let file = write(&dir, "drain.mcap", b"aaa").await;

        scan_once(&mut scanner).await;
        scanner.clear_rules().await.unwrap();
        assert_eq!(active_rule_ids(&scanner).await.len(), 1);

        files::delete(&file).await.unwrap();
        clock.advance(5);
        scan_once(&mut scanner).await;
        assert!(scanner.get_rules().await.unwrap().is_empty());
    }
}
