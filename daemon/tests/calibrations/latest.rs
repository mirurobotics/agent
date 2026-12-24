//! The latest calibrations store: its keys and capacity, write order, merging,
//! listing, content, invalidation, the prune when its worker starts, and
//! shutdown.

// internal crates
use crate::test_utils::calibrations::{latest_cals_layout, latest_store, received_at, reported};
use crate::test_utils::filesys::{dirs as test_dirs, files as test_files};
use miru_daemon::actor::SpawnedActor;
use miru_daemon::calibrations::{
    latest, CalibrationsErr, Filter, LatestStore, Report, ReportMetadata,
};
use miru_daemon::disk::layout::LatestCalsLayout;
use miru_daemon::filesys::{dirs, files, File, PathExt, WriteOptions};
use miru_daemon::models::InstanceFormat;

// external crates
use chrono::TimeDelta;
use futures::FutureExt;
use uuid::Uuid;

#[path = "latest_invalidate.rs"]
mod invalidate;

#[path = "latest_reads.rs"]
mod reads;

#[path = "latest_puts.rs"]
mod puts;

const DATA: &str = "offset: 1\n";

struct DuplicateKeys {
    split: ReportMetadata,
    joined: ReportMetadata,
}

struct Fixture {
    dir: test_dirs::TempDir,
    layout: LatestCalsLayout,
    store: LatestStore,
}

impl Fixture {
    async fn new() -> Self {
        Self::with_capacity(latest::DEFAULT_CAPACITY).await
    }

    async fn with_capacity(capacity: usize) -> Self {
        let dir = test_dirs::temp("latest_cals_test").unwrap();
        Self {
            layout: latest_cals_layout(&dir),
            store: latest_store(&dir, capacity).await,
            dir,
        }
    }

    async fn reopen(&self) -> LatestStore {
        latest_store(&self.dir, latest::DEFAULT_CAPACITY).await
    }

    fn spawn(&self) -> SpawnedActor<LatestStore> {
        LatestStore::spawn(64, latest_cals_layout(&self.dir), latest::DEFAULT_CAPACITY)
    }

    async fn entries(&self) -> Vec<ReportMetadata> {
        self.store.list(&Filter::default()).await.unwrap()
    }

    async fn content_ids(&self) -> Vec<Uuid> {
        let contents = dirs::files(&self.layout.contents()).await.unwrap();
        let mut ids: Vec<Uuid> = contents
            .iter()
            .map(|file| file.name().unwrap().parse().unwrap())
            .collect();
        ids.sort();
        ids
    }

    async fn block_content(&self, report_id: Uuid) {
        test_files::block_with_dir(&self.content_file(report_id)).await;
    }

    async fn corrupt_index(&self) {
        files::write_string(&self.layout.index(), "{", WriteOptions::OVERWRITE_ATOMIC)
            .await
            .unwrap();
    }

    // An agent that keyed the store by component, role and aspect could have left these.
    async fn write_duplicate_keys(&self) -> DuplicateKeys {
        let split = reported("arm", Some("left"), None);
        let joined = ReportMetadata {
            component: "arm-left".to_string(),
            role: None,
            ..reported_after(&split, 1)
        };
        let index = serde_json::json!({ "entries": [split, joined] });
        files::write_json(&self.layout.index(), &index, WriteOptions::OVERWRITE_ATOMIC)
            .await
            .unwrap();
        for report_id in [split.report_id, joined.report_id] {
            self.write_orphan(report_id).await;
        }
        DuplicateKeys { split, joined }
    }

    async fn write_orphan(&self, report_id: Uuid) {
        let file = self.content_file(report_id);
        files::write_string(&file, DATA, WriteOptions::OVERWRITE_ATOMIC)
            .await
            .unwrap();
    }

    fn content_file(&self, report_id: Uuid) -> File {
        self.layout.contents().file(&report_id.to_string())
    }
}

// ================================ SPAWN ================================= //
#[tokio::test]
async fn spawn_deletes_the_contents_no_entry_names() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm]).await;
    fixture.write_orphan(Uuid::new_v4()).await;

    fixture.reopen().await;

    assert_eq!(fixture.content_ids().await, [arm.report_id]);
}

// paused, so the read's retries don't wait in real time
#[tokio::test(start_paused = true)]
async fn spawn_keeps_contents_when_the_index_is_unreadable() {
    let fixture = Fixture::new().await;
    let orphan = Uuid::new_v4();
    fixture.write_orphan(orphan).await;
    let index_dir = fixture.layout.root.subdir("index.json");
    dirs::create(&index_dir).await.unwrap();

    fixture.reopen().await;

    assert_eq!(fixture.content_ids().await, [orphan]);
}

#[tokio::test]
async fn spawn_keeps_the_contents_when_the_index_is_corrupt() {
    let fixture = Fixture::new().await;
    let orphan = Uuid::new_v4();
    fixture.write_orphan(orphan).await;
    fixture.corrupt_index().await;

    fixture.reopen().await;

    assert_eq!(fixture.content_ids().await, [orphan]);
}

#[tokio::test]
async fn spawn_keeps_older_split_content_until_put_drops_it() {
    let fixture = Fixture::new().await;
    let keys = fixture.write_duplicate_keys().await;

    fixture.reopen().await;

    assert_eq!(fixture.entries().await, std::slice::from_ref(&keys.joined));
    let mut both = [keys.split.report_id, keys.joined.report_id];
    both.sort();
    assert_eq!(fixture.content_ids().await, both);

    let leg = reported("leg", None, None);
    put_all(&fixture.store, &[&leg]).await;
    fixture.reopen().await;

    let mut kept = [keys.joined.report_id, leg.report_id];
    kept.sort();
    assert_eq!(fixture.content_ids().await, kept);
}

// ================================ ERRORS ================================ //
#[tokio::test]
async fn a_corrupt_index_fails_every_call() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm]).await;
    fixture.corrupt_index().await;

    let errs = [
        fixture.store.put(arm.clone(), DATA).await.unwrap_err(),
        fixture
            .store
            .put_if_newer(arm.clone(), DATA)
            .await
            .unwrap_err(),
        fixture.store.list(&Filter::default()).await.unwrap_err(),
        fixture.store.get(arm.report_id).await.unwrap_err(),
        fixture
            .store
            .invalidate(arm.report_id, received_at())
            .await
            .unwrap_err(),
    ];

    for err in errs {
        assert!(matches!(err, CalibrationsErr::FileSysErr(_)), "{err:?}");
    }
}

// =============================== SHUTDOWN =============================== //
#[tokio::test]
async fn commands_after_shutdown_fail() {
    let fixture = Fixture::new().await;
    let store_actor = fixture.spawn();
    store_actor.handle.shutdown().await.unwrap();
    store_actor
        .worker_task
        .await
        .expect("the worker should exit and drop its receiver");
    let store = store_actor.handle;
    let arm = reported("arm", None, None);

    let errs = [
        store.put(arm.clone(), DATA).await.unwrap_err(),
        store.put_if_newer(arm.clone(), DATA).await.unwrap_err(),
        store.list(&Filter::default()).await.unwrap_err(),
        store.get(arm.report_id).await.unwrap_err(),
    ];

    for err in errs {
        assert!(
            matches!(err, CalibrationsErr::SendActorMessageErr(_)),
            "{err:?}"
        );
    }
}

#[tokio::test]
async fn a_command_queued_behind_shutdown_fails() {
    let fixture = Fixture::new().await;
    let store_actor = fixture.spawn();
    let filter = Filter::default();

    let (stopped, listed) = tokio::join!(
        store_actor.handle.shutdown(),
        store_actor.handle.list(&filter)
    );

    stopped.unwrap();
    let err = listed.unwrap_err();
    assert!(
        matches!(err, CalibrationsErr::ReceiveActorMessageErr(_)),
        "{err:?}"
    );
    store_actor.worker_task.await.unwrap();
}

#[tokio::test]
async fn a_caller_giving_up_does_not_stop_the_store() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    let filter = Filter::default();

    assert!(
        fixture.store.list(&filter).now_or_never().is_none(),
        "one poll should send the command without waiting for its reply"
    );

    put_all(&fixture.store, &[&arm]).await;
    assert_eq!(fixture.entries().await, [arm]);
}

#[tokio::test]
async fn dropping_every_handle_stops_the_store() {
    let fixture = Fixture::new().await;
    let store_actor = fixture.spawn();

    drop(store_actor.handle);

    store_actor.worker_task.await.unwrap();
}

// =============================== HELPERS ================================ //
fn reported_after(metadata: &ReportMetadata, secs: i64) -> ReportMetadata {
    ReportMetadata {
        reported_at: metadata.reported_at + TimeDelta::seconds(secs),
        ..newer(metadata)
    }
}

async fn put_all(store: &LatestStore, reports: &[&ReportMetadata]) {
    for &metadata in reports {
        store.put(metadata.clone(), DATA).await.unwrap();
    }
}

fn newer(metadata: &ReportMetadata) -> ReportMetadata {
    ReportMetadata {
        report_id: Uuid::new_v4(),
        ..metadata.clone()
    }
}
