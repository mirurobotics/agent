// standard crates
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

// internal crates
use crate::data_uploads::scan::{
    scanner_impl::tests::*, sink::StableFileSink, state_fixtures::HASH_AAAA,
};
use crate::models::FileRule;

// external crates
use chrono::{DateTime, Utc};

// a delivered StableFile carries the expected payload; dispatch is
// awaited inside scan(), so the sink is populated when the tick returns.
#[tokio::test]
async fn sink_receives_stable_file_payload() {
    let dir = test_dirs::temp("testing").unwrap();
    let glob = mcap_glob(&dir);

    let clock = StepClock::new(1000);
    let sink = RecordingSink::new();
    let mut scanner = new_scanner_with_sink(&clock, &sink);
    let rule = upload_rule("rule-1", &glob, 0);
    scanner
        .update_rules(deployment("dpl-1"), vec![rule])
        .await
        .unwrap();
    let file = write(&dir, "emit.mcap", b"aaaa").await;

    let mtime = files::last_modified(&file).await.unwrap();
    let expected = StableFile {
        file: file.clone(),
        size: 4,
        digest: HASH_AAAA.to_string(),
        mtime: DateTime::<Utc>::from(mtime),
        mtime_aliases: vec![],
        first_observed_at: DateTime::from_timestamp(1000, 0).unwrap(),
        last_observed_at: DateTime::from_timestamp(1001, 0).unwrap(),
        deployment_id: "dpl-1".to_string(),
        file_rule_id: "rule-1".to_string(),
    };

    scan_once(&mut scanner).await;
    tick(&mut scanner, &clock, 1).await;

    let events = sink.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, expected);
}

struct SnapshotProbeSink {
    state_path: File,
    seen: Arc<Mutex<Vec<usize>>>,
}

impl StableFileSink for SnapshotProbeSink {
    fn on_stable_file<'a>(
        &'a self,
        _file: StableFile,
        _rule: &'a FileRule,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            let snapshot = read_snapshot(&self.state_path).await;
            let ledgered = snapshot
                .rules
                .values()
                .map(|rule| rule.ledger_count())
                .sum();
            self.seen.lock().unwrap().push(ledgered);
        })
    }
}

// The ledger that marks a file as reported reaches disk only after the
// sinks have taken the file. If the agent died mid-dispatch, the
// on-disk snapshot would still hold the file as a candidate and the
// next process would re-emit it instead of losing it.
#[tokio::test]
async fn ledger_is_persisted_after_dispatch() {
    let dir = test_dirs::temp("testing").unwrap();
    let state_path = dir.file("scanner.json");
    let clock = StepClock::new(1000);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let probe = SnapshotProbeSink {
        state_path: state_path.clone(),
        seen: seen.clone(),
    };
    let mut scanner = ScannerImpl::new(ScannerArgs {
        now_fn: Arc::new(clock.now_fn()),
        sinks: vec![Arc::new(probe)],
        snapshot_file: Some(state_file(&state_path).await),
    })
    .unwrap();
    deploy(
        &mut scanner,
        vec![upload_rule(DEFAULT_RULE_ID, &mcap_glob(&dir), 0)],
    )
    .await;

    write(&dir, "a.mcap", b"aaa").await;
    scan_once(&mut scanner).await;
    tick(&mut scanner, &clock, 1).await;

    assert_eq!(
        *seen.lock().unwrap(),
        vec![0],
        "the ledger shouldn't record a file before its delivery"
    );
    let snapshot = read_snapshot(&state_path).await;
    let ledgered: usize = snapshot
        .rules
        .values()
        .map(|rule| rule.ledger_count())
        .sum();
    assert_eq!(ledgered, 1);
}

#[tokio::test]
async fn retention_only_rule_delivers_without_upload() {
    let dir = test_dirs::temp("testing").unwrap();
    let clock = StepClock::new(1000);
    let sink = RecordingSink::new();
    let mut scanner = new_scanner_with_sink(&clock, &sink);
    deploy(
        &mut scanner,
        vec![retention_only_rule(DEFAULT_RULE_ID, &mcap_glob(&dir), 0)],
    )
    .await;

    write(&dir, "keep.mcap", b"aaa").await;
    scan_once(&mut scanner).await;
    tick(&mut scanner, &clock, 1).await;

    let events = sink.events();
    assert_eq!(events.len(), 1);
    let (file, rule) = &events[0];
    assert_eq!(stable_name(file), "keep.mcap");
    assert_eq!(file.file_rule_id, DEFAULT_RULE_ID);
    assert_eq!(rule.upload, None);

    assert_eq!(ledger_count(&scanner).await, 1);
}

#[tokio::test]
async fn upload_rule_delivers_its_upload_block() {
    let mut fxtr = single_rule(0).await;
    write(&fxtr.dir, "up.mcap", b"aaa").await;
    scan_once(&mut fxtr.scanner).await;
    tick(&mut fxtr.scanner, &fxtr.clock, 1).await;

    let events = fxtr.sink.events();
    assert_eq!(events.len(), 1);
    let rule = events[0].1.clone();
    assert_eq!(
        rule.upload.map(|upload| upload.upload_collection_id),
        Some(format!("{DEFAULT_RULE_ID}-coll"))
    );
}

// scan() producing stable files with NO sinks attached does not error.
// Zero sinks cannot occur in the app (init always wires the upload
// sink) but is ScannerArgs::default(); this is the one test that
// exercises the empty-dispatch branch.
#[tokio::test]
async fn scan_with_no_sinks_does_not_error() {
    let dir = test_dirs::temp("testing").unwrap();
    let clock = StepClock::new(1000);
    let mut scanner = new_scanner_with_sinks(&clock, Vec::new());
    deploy(
        &mut scanner,
        vec![upload_rule(DEFAULT_RULE_ID, &mcap_glob(&dir), 0)],
    )
    .await;
    write(&dir, "nosink.mcap", b"aaa").await;

    scan_once(&mut scanner).await;
    tick(&mut scanner, &clock, 1).await;
    assert_eq!(ledger_count(&scanner).await, 1);
}

#[tokio::test]
async fn every_sink_receives_every_stable_file() {
    let dir = test_dirs::temp("testing").unwrap();
    let glob = mcap_glob(&dir);
    let clock = StepClock::new(1000);
    let first = RecordingSink::new();
    let second = RecordingSink::new();
    let mut scanner = new_scanner_with_sinks(
        &clock,
        vec![Arc::new(first.clone()), Arc::new(second.clone())],
    );
    deploy_single_rule(&mut scanner, &glob, 0).await;

    write(&dir, "fanout.mcap", b"aaa").await;
    scan_once(&mut scanner).await;
    tick(&mut scanner, &clock, 1).await;

    first.assert_one_stable("fanout.mcap");
    second.assert_one_stable("fanout.mcap");
}
