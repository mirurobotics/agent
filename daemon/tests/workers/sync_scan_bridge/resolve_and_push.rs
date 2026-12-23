// internal crates
use super::*;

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
