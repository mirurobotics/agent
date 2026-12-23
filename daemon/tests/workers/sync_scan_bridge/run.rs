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
    let (handle, shutdown_tx) = spawn_bridge(scanner.clone(), syncer.clone(), stores.clone());

    wait_until(|| scanner.update_rules_calls().len() == 1).await;

    shutdown_tx.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(5), handle)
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
    let (mut handle, shutdown_tx) = spawn_bridge(scanner.clone(), syncer, stores);

    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut handle)
            .await
            .is_err(),
        "worker returned instead of idling after subscribe error"
    );
    assert_eq!(scanner.update_rules_calls().len(), 0);
    assert_eq!(scanner.clear_rules_calls(), 0);

    shutdown_tx.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(5), handle)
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
    let (mut handle, shutdown_tx) =
        spawn_bridge(scanner.clone(), syncer.clone(), stores.clone());

    wait_until(|| scanner.clear_rules_calls() == 1).await;

    syncer.drop_transmitter();
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut handle)
            .await
            .is_err(),
        "worker returned instead of idling after the stream ended"
    );

    shutdown_tx.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(5), handle)
        .await
        .expect("run did not return after shutdown fired")
        .expect("run task panicked");
}
