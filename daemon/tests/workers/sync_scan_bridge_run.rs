// internal crates
use super::*;

// Firing the shutdown future makes run() return: the spawned task's JoinHandle
// completes.
#[tokio::test]
async fn shutdown_future_completes_run() {
    let stores = Arc::new(Stores::new().await);
    let rule1 = rule_with("r1", "/none/*.mcap", 0);
    stores
        .seed_deployed("dpl", "rel", std::slice::from_ref(&rule1))
        .await;

    let scanner = Arc::new(MockScanner::default());
    let syncer = Arc::new(MockSyncer::default());
    let worker = spawn_bridge(scanner.clone(), syncer.clone(), stores.clone());

    wait_until(|| scanner.update_rules_calls().len() == 1).await;

    worker.shutdown_tx.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(5), worker.handle)
        .await
        .expect("run did not return after shutdown fired")
        .expect("run task panicked");
}

// A subscribe error makes the worker idle (never touching the scanner)
// rather than return; the shutdown future is still the only exit.
#[tokio::test]
async fn subscribe_error_idles_until_shutdown() {
    let stores = Arc::new(Stores::new().await);
    let scanner = Arc::new(MockScanner::default());
    let syncer = Arc::new(MockSyncer::default());
    syncer.set_subscribe_fail(true);
    let mut worker = spawn_bridge(scanner.clone(), syncer, stores);

    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut worker.handle)
            .await
            .is_err(),
        "worker returned instead of idling after subscribe error"
    );
    assert_eq!(scanner.update_rules_calls().len(), 0);
    assert_eq!(scanner.clear_rules_calls(), 0);

    worker.shutdown_tx.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(5), worker.handle)
        .await
        .expect("run did not return after shutdown fired")
        .expect("run task panicked");
}

// When the sync event stream ends (all senders dropped) the worker idles
// rather than silently retiring; the shutdown future is still the only exit.
#[tokio::test]
async fn stream_end_idles_until_shutdown() {
    let stores = Arc::new(Stores::new().await);
    stores.seed_queued("dpl", "rel").await;

    let scanner = Arc::new(MockScanner::default());
    let syncer = Arc::new(MockSyncer::default());
    let mut worker = spawn_bridge(scanner.clone(), syncer.clone(), stores.clone());

    wait_until(|| scanner.clear_rules_calls() == 1).await;

    syncer.drop_transmitter();
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut worker.handle)
            .await
            .is_err(),
        "worker returned instead of idling after the stream ended"
    );

    worker.shutdown_tx.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(5), worker.handle)
        .await
        .expect("run did not return after shutdown fired")
        .expect("run task panicked");
}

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

// A Queued deployment clears scanner rules.
#[tokio::test]
async fn no_deployed_clears_rules() {
    let stores = Arc::new(Stores::new().await);
    stores.seed_queued("dpl", "rel").await;

    let bridge = Bridge::start(
        stores,
        Arc::new(MockScanner::default()),
        Arc::new(MockSyncer::default()),
    )
    .await;

    wait_until(|| bridge.scanner.clear_rules_calls() == 1).await;
    assert_eq!(bridge.scanner.update_rules_calls().len(), 0);

    fire_sync_success(&bridge.syncer);
    wait_until(|| bridge.scanner.clear_rules_calls() == 2).await;
    assert_eq!(bridge.scanner.update_rules_calls().len(), 0);
}

// A resolve error does not stop the worker.
#[tokio::test(start_paused = true)]
async fn resolve_error_worker_survives() {
    let stores = Arc::new(Stores::new().await);
    stores
        .deployments
        .write_if_absent(
            "dpl".to_string(),
            Deployment {
                id: "dpl".to_string(),
                activity_status: DplActivity::Deployed,
                release_id: "absent".to_string(),
                ..Default::default()
            },
            |_, _| false,
        )
        .await
        .unwrap();

    let bridge = Bridge::start(
        stores,
        Arc::new(MockScanner::default()),
        Arc::new(MockSyncer::default()),
    )
    .await;

    wait_until_all_tasks_idle().await;
    tokio::time::resume();
    assert_eq!(bridge.scanner.update_rules_calls().len(), 0);
    assert_eq!(bridge.scanner.clear_rules_calls(), 0);

    bridge.stores.put_rule("r1", "/none/*.mcap").await;
    bridge.stores.set_release_rules("absent", &["r1"]).await;
    wait_until(|| {
        fire_sync_success(&bridge.syncer);
        !bridge.scanner.update_rules_calls().is_empty()
    })
    .await;
    let payload = bridge.scanner.update_rules_calls()[0].1.clone();
    assert_eq!(rule_ids(&payload), rule_id_set(["r1"]));
    assert_eq!(bridge.scanner.clear_rules_calls(), 0);
}

async fn wait_until_all_tasks_idle() {
    tokio::time::sleep(Duration::from_millis(1)).await;
}

// An update_rules error does not stop the worker.
#[tokio::test]
async fn update_rules_error_worker_survives() {
    let stores = Arc::new(Stores::new().await);
    let rule1 = rule_with("r1", "/none/*.mcap", 0);
    stores
        .seed_deployed("dpl", "rel", std::slice::from_ref(&rule1))
        .await;

    let scanner = Arc::new(MockScanner::default());
    scanner.set_update_rules(|| {
        Err(ScanErr::InternalError(
            miru_daemon::data_uploads::scan::errors::InternalError {
                message: "boom".to_string(),
                trace: miru_daemon::trace!(),
            },
        ))
    });
    let bridge = Bridge::start(stores, scanner, Arc::new(MockSyncer::default())).await;

    wait_until(|| bridge.scanner.update_rules_calls().len() == 1).await;

    bridge.scanner.set_update_rules(|| Ok(()));
    fire_sync_success(&bridge.syncer);
    wait_until(|| bridge.scanner.update_rules_calls().len() == 2).await;
}

// A clear_rules error does not stop the worker.
#[tokio::test]
async fn clear_rules_error_worker_survives() {
    let stores = Arc::new(Stores::new().await);
    stores.seed_queued("dpl", "rel").await;

    let scanner = Arc::new(MockScanner::default());
    scanner.set_clear_rules(|| {
        Err(ScanErr::InternalError(
            miru_daemon::data_uploads::scan::errors::InternalError {
                message: "boom".to_string(),
                trace: miru_daemon::trace!(),
            },
        ))
    });
    let bridge = Bridge::start(stores, scanner, Arc::new(MockSyncer::default())).await;

    wait_until(|| bridge.scanner.clear_rules_calls() == 1).await;

    bridge.scanner.set_clear_rules(|| Ok(()));
    fire_sync_success(&bridge.syncer);
    wait_until(|| bridge.scanner.clear_rules_calls() == 2).await;
    assert_eq!(bridge.scanner.update_rules_calls().len(), 0);
}
