// standard crates
use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

// internal crates
use crate::data_uploads::scan::{
    scanner_impl::{ScannerArgs, ScannerImpl},
    sink::StableFileSink,
    state::{ScanSnapshotFile, ScannerSnapshot, StableFile},
};
use crate::filesys::{files, Dir, File, PathExt, WriteOptions};
use crate::models::{Deployment, DplActivity, FileRule, FileRuleSource, FileRuleUpload};
use crate::test_utils::filesys::dirs as test_dirs;

// external crates
use chrono::{DateTime, Utc};

/// A clock that tests step forward independently of wall-clock time.
#[derive(Clone)]
pub struct Clock {
    secs: Arc<AtomicI64>,
}

impl Clock {
    pub(super) fn new(start_secs: i64) -> Self {
        Self {
            secs: Arc::new(AtomicI64::new(start_secs)),
        }
    }

    pub(super) fn now_fn(&self) -> impl Fn() -> DateTime<Utc> {
        let secs = self.secs.clone();
        move || DateTime::from_timestamp(secs.load(Ordering::SeqCst), 0).unwrap()
    }

    pub(super) fn advance(&self, secs: i64) {
        self.secs.fetch_add(secs, Ordering::SeqCst);
    }
}

pub(super) fn retention_only_rule(rule_id: &str, glob: &str, window_secs: i64) -> FileRule {
    FileRule {
        upload: None,
        ..upload_rule(rule_id, glob, window_secs)
    }
}

/// Records every delivered pair; clones share the record.
#[derive(Clone, Default)]
pub struct RecordingSink {
    events: Arc<Mutex<Vec<(StableFile, FileRule)>>>,
}

impl RecordingSink {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn count(&self) -> usize {
        self.events.lock().unwrap().len()
    }

    pub(super) fn assert_one_stable(&self, name: &str) {
        assert_eq!(self.names(), vec![name.to_string()]);
    }

    pub(super) fn names(&self) -> Vec<String> {
        self.events()
            .iter()
            .map(|(stable_file, _)| stable_name(stable_file))
            .collect()
    }

    pub(super) fn events(&self) -> Vec<(StableFile, FileRule)> {
        self.events.lock().unwrap().clone()
    }
}

impl StableFileSink for RecordingSink {
    fn on_stable_file<'a>(
        &'a self,
        file: StableFile,
        rule: &'a FileRule,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            tokio::task::yield_now().await;
            self.events.lock().unwrap().push((file, rule.clone()));
        })
    }
}

pub(super) fn upload_rule(rule_id: &str, glob: &str, window_secs: i64) -> FileRule {
    rule_in_collection(rule_id, &format!("{rule_id}-coll"), glob, window_secs)
}

pub(super) fn rule_in_collection(
    rule_id: &str,
    upload_collection_id: &str,
    glob: &str,
    window_secs: i64,
) -> FileRule {
    FileRule {
        id: rule_id.to_string(),
        upload: Some(FileRuleUpload {
            upload_collection_id: upload_collection_id.to_string(),
            ..Default::default()
        }),
        source: FileRuleSource {
            glob: glob.to_string(),
            stability_window_secs: window_secs,
        },
        ..Default::default()
    }
}

pub(super) const DEFAULT_RULE_ID: &str = "r";

pub(super) async fn single_rule(window: i64) -> (test_dirs::TempDir, Clock, ScannerImpl) {
    let dir = test_dirs::temp("testing").unwrap();
    let glob = format!("{}/*.mcap", dir.path().display());
    let clock = Clock::new(1000);
    let mut scanner = new_scanner(&clock);
    deploy_single_rule(&mut scanner, &glob, window).await;
    (dir, clock, scanner)
}

pub(super) fn new_scanner(clock: &Clock) -> ScannerImpl {
    let (scanner, _sink) = new_scanner_with_sink(clock);
    scanner
}

pub(super) async fn single_rule_with_sink(
    window: i64,
) -> (test_dirs::TempDir, Clock, ScannerImpl, RecordingSink) {
    let dir = test_dirs::temp("testing").unwrap();
    let glob = format!("{}/*.mcap", dir.path().display());
    let clock = Clock::new(1000);
    let (mut scanner, sink) = new_scanner_with_sink(&clock);
    deploy_single_rule(&mut scanner, &glob, window).await;
    (dir, clock, scanner, sink)
}

pub(super) fn new_scanner_with_sink(clock: &Clock) -> (ScannerImpl, RecordingSink) {
    let sink = RecordingSink::new();
    let scanner = new_scanner_with_sinks(clock, vec![Arc::new(sink.clone())]);
    (scanner, sink)
}

pub(super) fn new_scanner_with_sinks(
    clock: &Clock,
    sinks: Vec<Arc<dyn StableFileSink>>,
) -> ScannerImpl {
    ScannerImpl::new(ScannerArgs {
        now_fn: Arc::new(clock.now_fn()),
        sinks,
        snapshot_file: None,
    })
    .unwrap()
}

pub(super) async fn deploy_single_rule(scanner: &mut ScannerImpl, glob: &str, window: i64) {
    scanner
        .update_rules(
            deployment("d"),
            vec![upload_rule(DEFAULT_RULE_ID, glob, window)],
        )
        .await
        .unwrap();
}

pub(super) fn collection_ids(rules: &[FileRule]) -> BTreeSet<String> {
    rules
        .iter()
        .filter_map(|rule| rule.upload.as_ref())
        .map(|upload| upload.upload_collection_id.clone())
        .collect()
}

pub(super) async fn write(dir: &Dir, name: &str, bytes: &[u8]) -> File {
    let file = dir.file(name);
    files::write_bytes(&file, bytes, WriteOptions::OVERWRITE_ATOMIC)
        .await
        .unwrap();
    file
}

pub(super) fn stable_name(stable_file: &StableFile) -> String {
    stable_file
        .file
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string()
}

pub(super) async fn tick(scanner: &mut ScannerImpl, clock: &Clock, secs: i64) {
    clock.advance(secs);
    scanner.scan().await.unwrap();
}

pub(super) async fn scan_once(scanner: &mut ScannerImpl) {
    scanner.scan().await.unwrap();
}

pub(super) async fn ledger_count(scanner: &ScannerImpl) -> usize {
    scanner.get_ledger_count().await.unwrap()
}

pub(super) async fn active_rule_ids(scanner: &ScannerImpl) -> BTreeSet<String> {
    rule_ids(&scanner.get_rules().await.unwrap())
}

pub(super) async fn read_snapshot(file: &File) -> ScannerSnapshot {
    files::read_json(file).await.unwrap()
}

pub(super) fn rule_ids(rules: &[FileRule]) -> BTreeSet<String> {
    rules.iter().map(|rule| rule.id.clone()).collect()
}

pub(super) struct PersistedScannerFixture {
    pub(super) dir: test_dirs::TempDir,
    pub(super) clock: Clock,
    pub(super) scanner: ScannerImpl,
    pub(super) state_path: File,
}

pub(super) async fn persisted_rule(window: i64) -> PersistedScannerFixture {
    let dir = test_dirs::temp("testing").unwrap();
    let state_path = dir.file("scanner.json");
    let clock = Clock::new(1000);
    let mut scanner = new_persisted(&clock, &state_path).await;
    let glob = mcap_glob(&dir);
    let rule = upload_rule(DEFAULT_RULE_ID, &glob, window);
    deploy(&mut scanner, vec![rule]).await;
    PersistedScannerFixture {
        dir,
        clock,
        scanner,
        state_path,
    }
}

pub(super) async fn deploy(scanner: &mut ScannerImpl, rules: Vec<FileRule>) {
    scanner.update_rules(deployment("d"), rules).await.unwrap();
}

pub(super) fn deployment(id: &str) -> Deployment {
    Deployment {
        id: id.to_string(),
        activity_status: DplActivity::Deployed,
        release_id: id.to_string(),
        ..Default::default()
    }
}

pub(super) async fn new_persisted(clock: &Clock, file: &File) -> ScannerImpl {
    ScannerImpl::new(ScannerArgs {
        now_fn: Arc::new(clock.now_fn()),
        sinks: vec![Arc::new(RecordingSink::new())],
        snapshot_file: Some(state_file(file).await),
    })
    .unwrap()
}

pub(super) async fn state_file(file: &File) -> ScanSnapshotFile {
    ScanSnapshotFile::new_with_default(file.clone(), ScannerSnapshot::default())
        .await
        .unwrap()
}

pub(super) fn mcap_glob(dir: &Dir) -> String {
    format!("{}/*.mcap", dir.path().display())
}
