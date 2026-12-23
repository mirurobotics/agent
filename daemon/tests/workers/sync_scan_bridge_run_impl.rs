// internal crates
use super::*;

// At startup the worker seeds the scanner exactly once from the currently Deployed
// deployment's rules, without waiting for any event.
#[tokio::test]
async fn startup_seeds_scanner_with_deployed_rules() {
    let stores = Arc::new(Stores::new().await);
    let rule1 = rule_with("r1", "/none/*.mcap", 0);
    let rule2 = rule_with("r2", "/none/*.mcap", 0);
    stores.seed_deployed("dpl", "rel", &[rule1, rule2]).await;

    let bridge = Bridge::start(
        stores,
        Arc::new(MockScanner::default()),
        Arc::new(MockSyncer::default()),
    )
    .await;

    let payload = await_nth_update_rules(&bridge.scanner, 1).await;
    assert_eq!(bridge.scanner.update_rules_calls()[0].0.id, "dpl");
    assert_eq!(rule_ids(&payload), rule_id_set(["r1", "r2"]));
    assert_eq!(bridge.scanner.clear_rules_calls(), 0);
}

// A SyncSuccess event re-resolves from disk: after mutating the deployed release to
// reference a different rule set, the next update_rules reflects it.
#[tokio::test]
async fn sync_success_reresolves_changed_disk() {
    let stores = Arc::new(Stores::new().await);
    let rule1 = rule_with("r1", "/none/*.mcap", 0);
    stores
        .seed_deployed("dpl", "rel", std::slice::from_ref(&rule1))
        .await;

    let bridge = Bridge::start(
        stores,
        Arc::new(MockScanner::default()),
        Arc::new(MockSyncer::default()),
    )
    .await;

    let payload = await_nth_update_rules(&bridge.scanner, 1).await;
    assert_eq!(rule_ids(&payload), rule_id_set(["r1"]));

    bridge.stores.put_rule("r2", "/none/*.mcap").await;
    bridge.stores.set_release_rules("rel", &["r1", "r2"]).await;

    fire_sync_success(&bridge.syncer);
    let payload = await_nth_update_rules(&bridge.scanner, 2).await;
    assert_eq!(rule_ids(&payload), rule_id_set(["r1", "r2"]));
}
