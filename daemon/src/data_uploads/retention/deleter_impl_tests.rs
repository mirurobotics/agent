// standard crates
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

// internal crates
use crate::cooldown;
use crate::data_uploads::retention::{
    deleter_impl::{DeleterArgs, DeleterImpl, SweepOutcome},
    job::Job,
    queue::{DeleteQueueSnapshot, DeleteQueueSnapshotFile},
};
use crate::filesys::{files, File, PathExt, WriteOptions};
use crate::test_utils::{
    filesys::dirs as test_dirs, filesys::files as test_files, retention::undeletable_dir_job,
};

// external crates
use chrono::{DateTime, Utc};

#[path = "deleter_impl_queue_tests.rs"]
mod queue;

/// A clock that tests step forward independently of wall-clock time.
#[derive(Clone)]
pub struct Clock {
    secs: Arc<AtomicI64>,
}

impl Clock {
    pub fn new(start_secs: i64) -> Self {
        Self {
            secs: Arc::new(AtomicI64::new(start_secs)),
        }
    }

    pub fn now_fn(&self) -> impl Fn() -> DateTime<Utc> {
        let secs = self.secs.clone();
        move || DateTime::from_timestamp(secs.load(Ordering::SeqCst), 0).unwrap()
    }

    pub fn advance(&self, secs: i64) {
        self.secs.fetch_add(secs, Ordering::SeqCst);
    }
}

// =============================== TEST HELPERS ================================= //
async fn temp_file(contents: &[u8]) -> test_files::TempFile {
    let tmp = test_files::temp("delete-sweep-test").unwrap();
    files::write_bytes(tmp.file(), contents, WriteOptions::OVERWRITE_NONATOMIC)
        .await
        .unwrap();
    tmp
}

async fn make_job(file: &File, observed_secs: i64, ttl_secs: u64) -> Job {
    let observed_at = DateTime::from_timestamp(observed_secs, 0).unwrap();
    Job {
        file: file.clone(),
        size: files::size(file).await.unwrap(),
        digest: files::sha256(file).await.unwrap(),
        mtime: DateTime::<Utc>::from(files::last_modified(file).await.unwrap()),
        first_observed_at: observed_at,
        last_observed_at: observed_at,
        ttl_secs,
        file_rule_id: "file_rule_1".to_string(),
        deployment_id: "dpl_1".to_string(),
    }
}

const NO_BACKOFF: cooldown::Backoff = cooldown::Backoff {
    base_secs: 0,
    growth_factor: 2,
    max_secs: 0,
};

fn deleter(clock: &Clock) -> DeleterImpl {
    DeleterImpl::new(DeleterArgs {
        now_fn: Arc::new(clock.now_fn()),
        backoff: NO_BACKOFF,
        ..DeleterArgs::default()
    })
}

async fn snapshot_file(file: &File) -> DeleteQueueSnapshotFile {
    DeleteQueueSnapshotFile::new_with_default(file.clone(), DeleteQueueSnapshot::default())
        .await
        .unwrap()
}

fn at(secs: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(secs, 0).unwrap()
}

fn wedged_job(file: File) -> Job {
    let observed_at = DateTime::from_timestamp(1000, 0).unwrap();
    Job {
        file,
        size: 0,
        digest: "sha256:unused".to_string(),
        mtime: DateTime::from_timestamp(1000, 0).unwrap(),
        first_observed_at: observed_at,
        last_observed_at: observed_at,
        ttl_secs: 0,
        file_rule_id: "rule_1".to_string(),
        deployment_id: "dpl_1".to_string(),
    }
}

#[path = "deleter_impl_sweep_tests.rs"]
mod sweep;
