//! The latest calibrations store: its keys and capacity, write order, merging,
//! listing, content, invalidation, the prune when its worker starts, and
//! shutdown.

// internal crates
use crate::test_utils::calibrations::{latest_cals_layout, latest_store, received_at, reported};
use crate::test_utils::filesys::{dirs as test_dirs, files as test_files};
use miru_daemon::calibrations::{
    latest, CalibrationsErr, Filter, LatestStore, Report, ReportMetadata,
};
use miru_daemon::disk::layout::LatestCalsLayout;
use miru_daemon::filesys::{dirs, files, File, PathExt, WriteOptions};
use miru_daemon::models::InstanceFormat;

// external crates
use chrono::TimeDelta;
use futures::FutureExt;
use tokio::task::JoinHandle;
use uuid::Uuid;

mod put;
mod put_if_newer;

const DATA: &str = "offset: 1\n";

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

    fn spawn(&self) -> (LatestStore, JoinHandle<()>) {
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
    async fn write_duplicate_keys(&self) -> (ReportMetadata, ReportMetadata) {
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
        (split, joined)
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
    let (split, joined) = fixture.write_duplicate_keys().await;

    fixture.reopen().await;

    assert_eq!(fixture.entries().await, std::slice::from_ref(&joined));
    let mut both = [split.report_id, joined.report_id];
    both.sort();
    assert_eq!(fixture.content_ids().await, both);

    let leg = reported("leg", None, None);
    put_all(&fixture.store, &[&leg]).await;
    fixture.reopen().await;

    let mut kept = [joined.report_id, leg.report_id];
    kept.sort();
    assert_eq!(fixture.content_ids().await, kept);
}

// ================================= LIST ================================= //
#[tokio::test]
async fn list_sorts_by_key() {
    let fixture = Fixture::new().await;
    let sorted = [
        reported("arm", None, None),
        reported("arm", Some("left"), None),
        reported("arm", Some("left"), Some("offset")),
        reported("arm", Some("left"), Some("pose")),
        reported("arm", None, Some("pose")),
        reported("arm", Some("right"), None),
        reported("leg", None, None),
    ];
    let shuffled = [4, 0, 6, 2, 5, 1, 3].map(|i| &sorted[i]);
    put_all(&fixture.store, &shuffled).await;

    let entries = fixture.store.list(&Filter::default()).await.unwrap();

    assert_eq!(entries, sorted);
}

#[tokio::test]
async fn list_filters_by_component_role_and_aspect() {
    let fixture = Fixture::new().await;
    let matched = reported("arm", Some("left"), Some("pose"));
    let other_component = reported("leg", Some("left"), Some("pose"));
    let other_role = reported("arm", Some("right"), Some("pose"));
    let other_aspect = reported("arm", Some("left"), Some("offset"));
    let bare = reported("arm", None, None);
    let role_only = reported("arm", Some("left"), None);
    let aspect_only = reported("arm", None, Some("pose"));
    let reports = [
        &matched,
        &other_component,
        &other_role,
        &other_aspect,
        &bare,
        &role_only,
        &aspect_only,
    ];
    put_all(&fixture.store, &reports).await;
    let cases = [
        (
            Filter {
                legacy_component: vec!["arm".to_string(), "wrist".to_string()],
                role: vec![Some("left".to_string())],
                aspect: vec![Some("pose".to_string())],
                component: vec![],
            },
            &matched,
        ),
        (
            Filter {
                role: vec![None],
                aspect: vec![None],
                ..Filter::default()
            },
            &bare,
        ),
    ];

    for (filter, want) in cases {
        let entries = fixture.store.list(&filter).await.unwrap();
        assert_eq!(entries, std::slice::from_ref(want), "{filter:?}");
    }
}

#[tokio::test]
async fn list_filters_by_component() {
    let fixture = Fixture::new().await;
    let bare = reported("arm", None, None);
    let with_role = reported("arm", Some("left"), None);
    put_all(&fixture.store, &[&bare, &with_role]).await;
    let cases = [("arm-left", &with_role), ("arm", &bare)];

    for (key, want) in cases {
        let filter = Filter {
            component: vec![key.to_string()],
            ..Filter::default()
        };
        let entries = fixture.store.list(&filter).await.unwrap();
        assert_eq!(entries, std::slice::from_ref(want), "{filter:?}");
    }
}

// ================================= GET ================================== //
#[tokio::test]
async fn get_returns_the_report() {
    let fixture = Fixture::new().await;
    let mut arm = reported("arm", None, None);
    arm.format = InstanceFormat::Yaml;
    put_all(&fixture.store, &[&arm]).await;

    let report = fixture.store.get(arm.report_id).await.unwrap();

    let expected = Report {
        metadata: arm,
        data: DATA.to_string(),
    };
    assert_eq!(report, expected);
}

#[tokio::test]
async fn get_is_not_found_for_an_unknown_report() {
    let fixture = Fixture::new().await;
    put_all(&fixture.store, &[&reported("arm", None, None)]).await;

    let err = fixture.store.get(Uuid::new_v4()).await.unwrap_err();

    assert!(matches!(err, CalibrationsErr::NotFoundErr(_)), "{err:?}");
}

#[tokio::test]
async fn get_is_not_found_when_no_entry_names_it() {
    let fixture = Fixture::new().await;
    let unnamed = Uuid::new_v4();
    fixture.write_orphan(unnamed).await;

    let err = fixture.store.get(unnamed).await.unwrap_err();

    assert!(matches!(err, CalibrationsErr::NotFoundErr(_)), "{err:?}");
}

#[tokio::test]
async fn get_is_not_found_when_its_content_file_is_missing() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm]).await;
    files::delete(&fixture.content_file(arm.report_id))
        .await
        .unwrap();

    let err = fixture.store.get(arm.report_id).await.unwrap_err();

    assert!(matches!(err, CalibrationsErr::NotFoundErr(_)), "{err:?}");
}

// ============================== INVALIDATE ============================== //
#[tokio::test]
async fn invalidate_marks_the_entry_and_returns_it() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm]).await;
    let invalidated_at = received_at() + TimeDelta::hours(1);

    let invalidated = fixture
        .store
        .invalidate(arm.report_id, invalidated_at)
        .await
        .unwrap();

    let expected = ReportMetadata {
        invalidated_at: Some(invalidated_at),
        ..arm
    };
    assert_eq!(invalidated, expected);
    assert_eq!(
        fixture
            .reopen()
            .await
            .list(&Filter::default())
            .await
            .unwrap(),
        [expected]
    );
}

#[tokio::test]
async fn invalidate_keeps_the_first_invalidation() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm]).await;
    let first = fixture
        .store
        .invalidate(arm.report_id, received_at())
        .await
        .unwrap();

    let second = fixture
        .store
        .invalidate(arm.report_id, received_at() + TimeDelta::hours(1))
        .await
        .unwrap();

    assert_eq!(second, first);
    assert_eq!(fixture.entries().await, [first]);
}

#[tokio::test]
async fn invalidate_is_not_found_for_replaced_or_unknown() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm, &newer(&arm)]).await;

    for report_id in [arm.report_id, Uuid::new_v4()] {
        let err = fixture
            .store
            .invalidate(report_id, received_at())
            .await
            .unwrap_err();
        assert!(matches!(err, CalibrationsErr::NotFoundErr(_)), "{err:?}");
    }
}

#[tokio::test]
async fn a_newer_report_replaces_an_invalidated_entry() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm]).await;
    fixture
        .store
        .invalidate(arm.report_id, received_at())
        .await
        .unwrap();
    let replacement = newer(&arm);

    put_all(&fixture.store, &[&replacement]).await;

    assert_eq!(fixture.entries().await, [replacement]);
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

// The index is a directory until 10 ms, between the first read and the first
// retry at 50 ms. Time is paused, so the order is fixed.
#[tokio::test(start_paused = true)]
async fn list_retries_an_index_read_that_fails_for_a_moment() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm]).await;
    let index = fixture.layout.index();
    let saved = files::read_string(&index).await.unwrap();
    test_files::block_with_dir(&index).await;

    let fixer = tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        tokio::fs::remove_dir(index.path()).await.unwrap();
        files::write_string(&index, &saved, WriteOptions::OVERWRITE_ATOMIC)
            .await
            .unwrap();
    });

    let entries = fixture.store.list(&Filter::default()).await.unwrap();
    fixer.await.unwrap();
    assert_eq!(entries, [arm]);
}

#[tokio::test]
async fn get_fails_when_its_content_file_cannot_be_read() {
    let fixture = Fixture::new().await;
    let arm = reported("arm", None, None);
    put_all(&fixture.store, &[&arm]).await;
    fixture.block_content(arm.report_id).await;

    let err = fixture.store.get(arm.report_id).await.unwrap_err();

    assert!(matches!(err, CalibrationsErr::FileSysErr(_)), "{err:?}");
}

// =============================== SHUTDOWN =============================== //
#[tokio::test]
async fn commands_after_shutdown_fail() {
    let fixture = Fixture::new().await;
    let (store, handle) = fixture.spawn();
    store.shutdown().await.unwrap();
    handle
        .await
        .expect("the worker should exit and drop its receiver");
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
    let (store, handle) = fixture.spawn();
    let filter = Filter::default();

    let (stopped, listed) = tokio::join!(store.shutdown(), store.list(&filter));

    stopped.unwrap();
    let err = listed.unwrap_err();
    assert!(
        matches!(err, CalibrationsErr::ReceiveActorMessageErr(_)),
        "{err:?}"
    );
    handle.await.unwrap();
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
    let (store, handle) = fixture.spawn();

    drop(store);

    handle.await.unwrap();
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
