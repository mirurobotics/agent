// standard crates
use std::sync::atomic::{AtomicI64, Ordering};

// internal crates
use crate::data_uploads::scan::scanner_impl::tests::*;
use crate::models::{FileRuleSource, FileRuleUpload};

/// A clock that tests step forward independently of wall-clock time.
#[derive(Clone)]
pub(super) struct Clock {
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
pub(super) struct RecordingSink {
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
