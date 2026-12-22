// standard crates
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

// internal crates
use crate::mocks::{scanner::MockScanner, syncer::MockSyncer};
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::data_uploads::scan::ScanErr;
use miru_daemon::disk::{self, Layout};
use miru_daemon::filesys::Overwrite;
use miru_daemon::models::{Deployment, DplActivity, FileRule, FileRuleSource, Release};
use miru_daemon::sync::syncer::SyncEvent;
use miru_daemon::workers::sync_scan_bridge;

// external crates
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

// =============================== TEST HELPERS ================================= //
struct Stores {
    _dir: test_dirs::TempDir,
    deployments: Arc<disk::Deployments>,
    releases: Arc<disk::Releases>,
    file_rules: Arc<disk::FileRules>,
}

impl Stores {
    async fn new() -> Self {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let (deployments, _) = disk::Deployments::spawn(64, layout.deployments(), 1000)
            .await
            .unwrap();
        let (releases, _) = disk::Releases::spawn(64, layout.releases(), 1000)
            .await
            .unwrap();
        let (file_rules, _) = disk::FileRules::spawn(64, layout.file_rules(), 1000)
            .await
            .unwrap();
        Self {
            _dir: dir,
            deployments: Arc::new(deployments),
            releases: Arc::new(releases),
            file_rules: Arc::new(file_rules),
        }
    }

    async fn seed_deployed(&self, dpl_id: &str, release_id: &str, rules: &[FileRule]) {
        self.deployments
            .write_if_absent(
                dpl_id.to_string(),
                Deployment {
                    id: dpl_id.to_string(),
                    activity_status: DplActivity::Deployed,
                    release_id: release_id.to_string(),
                    ..Default::default()
                },
                |_, _| false,
            )
            .await
            .unwrap();
        self.releases
            .write_if_absent(
                release_id.to_string(),
                Release {
                    id: release_id.to_string(),
                    file_rule_ids: rules.iter().map(|rule| rule.id.clone()).collect(),
                    ..Default::default()
                },
                |_, _| false,
            )
            .await
            .unwrap();
        for rule in rules {
            self.file_rules
                .write_if_absent(rule.id.clone(), rule.clone(), |_, _| false)
                .await
                .unwrap();
        }
    }

    async fn seed_queued(&self, dpl_id: &str, release_id: &str) {
        self.deployments
            .write_if_absent(
                dpl_id.to_string(),
                Deployment {
                    id: dpl_id.to_string(),
                    activity_status: DplActivity::Queued,
                    release_id: release_id.to_string(),
                    ..Default::default()
                },
                |_, _| false,
            )
            .await
            .unwrap();
    }

    async fn put_rule(&self, id: &str, glob: &str) {
        self.file_rules
            .write_if_absent(id.to_string(), rule_with(id, glob, 0), |_, _| false)
            .await
            .unwrap();
    }

    async fn set_release_rules(&self, release_id: &str, rule_ids: &[&str]) {
        self.releases
            .write(
                release_id.to_string(),
                Release {
                    id: release_id.to_string(),
                    file_rule_ids: rule_ids.iter().map(|id| id.to_string()).collect(),
                    ..Default::default()
                },
                |_, _| false,
                Overwrite::Allow,
            )
            .await
            .unwrap();
    }
}

fn rule_with(id: &str, glob: &str, window_secs: i64) -> FileRule {
    FileRule {
        id: id.to_string(),
        source: FileRuleSource {
            glob: glob.to_string(),
            stability_window_secs: window_secs,
        },
        ..Default::default()
    }
}

fn rule_ids(rules: &[FileRule]) -> BTreeSet<String> {
    rules.iter().map(|rule| rule.id.clone()).collect()
}

fn rule_id_set<const N: usize>(ids: [&str; N]) -> BTreeSet<String> {
    ids.iter().map(|id| id.to_string()).collect()
}

async fn wait_until<F>(cond: F)
where
    F: Fn() -> bool,
{
    let poll = async {
        while !cond() {
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(Duration::from_secs(5), poll)
        .await
        .expect("condition not met within timeout");
}

async fn await_nth_update_rules(scanner: &MockScanner, count: usize) -> Vec<FileRule> {
    wait_until(|| scanner.update_rules_calls().len() == count).await;
    scanner.update_rules_calls()[count - 1].1.clone()
}

fn fire_sync_success(syncer: &MockSyncer) {
    syncer
        .get_transmitter()
        .send(SyncEvent::SyncSuccess)
        .unwrap();
}

fn spawn_bridge(
    scanner: Arc<MockScanner>,
    syncer: Arc<MockSyncer>,
    stores: Arc<Stores>,
) -> (JoinHandle<()>, oneshot::Sender<()>) {
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let shutdown_signal = Box::pin(async move {
        let _ = shutdown_rx.await;
    });
    let storage = sync_scan_bridge::Storage {
        deployments: stores.deployments.clone(),
        releases: stores.releases.clone(),
        file_rules: stores.file_rules.clone(),
    };
    let handle = tokio::spawn(async move {
        sync_scan_bridge::run(scanner.as_ref(), syncer.as_ref(), &storage, shutdown_signal).await;
    });
    (handle, shutdown_tx)
}

struct Bridge {
    stores: Arc<Stores>,
    scanner: Arc<MockScanner>,
    syncer: Arc<MockSyncer>,
    handle: JoinHandle<()>,
    _shutdown: oneshot::Sender<()>,
}

impl Bridge {
    // The worker reads disk once at startup, so seed the stores first.
    async fn start(
        stores: Arc<Stores>,
        scanner: Arc<MockScanner>,
        syncer: Arc<MockSyncer>,
    ) -> Bridge {
        let (handle, shutdown) = spawn_bridge(scanner.clone(), syncer.clone(), stores.clone());
        Bridge {
            stores,
            scanner,
            syncer,
            handle,
            _shutdown: shutdown,
        }
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

// =============================== TESTS ======================================= //
pub mod run {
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
        // lint:allow(funccomment) — dropping `stores` would delete the worker's temp dir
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
}

pub mod run_impl {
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
}

pub mod resolve_and_push {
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
    #[tokio::test]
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

        wait_until(|| true).await;
        assert_eq!(bridge.scanner.update_rules_calls().len(), 0);
        assert_eq!(bridge.scanner.clear_rules_calls(), 0);

        bridge.stores.put_rule("r1", "/none/*.mcap").await;
        bridge.stores.set_release_rules("absent", &["r1"]).await;
        // lint:allow(funccomment) — an event sent before the worker subscribes is never seen
        wait_until(|| {
            fire_sync_success(&bridge.syncer);
            !bridge.scanner.update_rules_calls().is_empty()
        })
        .await;
        let payload = bridge.scanner.update_rules_calls()[0].1.clone();
        assert_eq!(rule_ids(&payload), rule_id_set(["r1"]));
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
}
