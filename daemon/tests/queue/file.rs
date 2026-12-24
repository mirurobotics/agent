//! The generic [`FileQueue`] suite, written once and instantiated per worker.
//!
//! Every case is written once as a generic function in [`cases`] over
//! `J: QueueJob`, grouped into a submodule named for the queue method it
//! exercises. Each worker's own test file (`upload/queue.rs`,
//! `retention/queue.rs`) invokes [`queue_suite!`] with its job factory, which
//! emits one `mod` per group holding one `#[tokio::test]` per case, each named
//! exactly after the case function — so a failing test path
//! (`upload::queue::enqueue::persists`) greps straight to its body. The
//! suite therefore runs against `upload::Job` (always ready on arrival) and
//! `retention::Job` (ready only once its TTL elapses), proving the `ready_at` hook
//! in both states.
//!
//! This file itself contains no tests: only the fixtures, the macro,
//! and the generic cases, most of them in `file_<topic>.rs`, one or more groups to a file.

// standard crates
use std::time::Duration;

// internal crates
use crate::test_utils::filesys::{dirs as test_dirs, files as test_files};
use miru_daemon::filesys::{files, File, WriteOptions};
use miru_daemon::queue::{
    EnqueueErr, FileQueue, NextAttempt, Persistence, QueueEntry, QueueJob, QueueSnapshot,
    QueueSnapshotFile,
};

// external crates
use chrono::{DateTime, TimeDelta, Utc};
use uuid::Uuid;

pub const DEFAULT_CAPACITY: usize = 4096;

async fn enqueue_waiting<J: QueueJob>(
    queue: &mut FileQueue<J>,
    job: J,
    attempts: u32,
    next_attempt_at: DateTime<Utc>,
) {
    let id = enqueue(queue, job).await;
    assert!(queue.retry(id, attempts, next_attempt_at).await);
}

/// `enqueue` without requiring the error to be `Debug`. Returns the new id.
pub async fn enqueue<J: QueueJob>(queue: &mut FileQueue<J>, job: J) -> Uuid {
    let Ok(id) = queue.enqueue(job).await else {
        panic!("enqueue was rejected");
    };
    id
}

async fn drain<J: QueueJob>(queue: &mut FileQueue<J>) -> Vec<J> {
    let mut out = Vec::new();
    while let Some(entry) = queue.next_ready(now()) {
        out.push(entry.job);
        queue.ack(entry.id).await;
    }
    out
}

/// Both job factories produce jobs that are due at this instant.
pub fn now() -> DateTime<Utc> {
    DateTime::from_timestamp(2000, 0).unwrap()
}

async fn on_disk<J: QueueJob>(path: &File) -> Vec<J> {
    open::<J>(path)
        .await
        .read()
        .entries
        .iter()
        .map(|entry| entry.job.clone())
        .collect()
}

async fn open<J: QueueJob>(path: &File) -> QueueSnapshotFile<J> {
    QueueSnapshotFile::<J>::new_with_default(path.clone(), QueueSnapshot::<J>::default())
        .await
        .unwrap()
}

fn queued<J: QueueJob>(queue: &FileQueue<J>) -> Vec<J> {
    queue.iter().map(|entry| entry.job.clone()).collect()
}

fn jobs<J: QueueJob>(make: fn(&str) -> J, stems: &[&str]) -> Vec<J> {
    stems.iter().copied().map(make).collect()
}

struct TempPath {
    _dir: test_dirs::TempDir,
    path: File,
}

fn temp_path(name: &str) -> TempPath {
    let dir = test_dirs::temp(name).unwrap();
    let path = dir.file("queue.json");
    TempPath { _dir: dir, path }
}

// ============================== GENERIC CASES ==================================== //
/// Each case is named after its generated test; [`super::queue_suite`] lists them.
#[path = "."]
pub mod cases {
    use super::*;

    // ----------------------------- from_snapshot --------------------------------- //
    #[path = "file_from_snapshot.rs"]
    pub mod from_snapshot;

    #[path = "file_enqueueing.rs"]
    mod enqueueing;
    pub use enqueueing::{durability, durable, enqueue};

    // --------------------------------- iter -------------------------------------- //
    pub mod iter {
        use super::*;

        pub async fn yields_in_order_read_only<J: QueueJob>(make: fn(&str) -> J) {
            let mut queue = FileQueue::<J>::new(DEFAULT_CAPACITY);
            for name in ["a.log", "b.log"] {
                enqueue(&mut queue, make(name)).await;
            }

            assert_eq!(queued(&queue), jobs(make, &["a.log", "b.log"]));
            assert_eq!(queue.len(), 2);
        }
    }

    #[path = "file_readiness.rs"]
    mod readiness;
    pub use readiness::{
        count_ready, earliest_next_attempt, next_attempt, next_ready, reset_invalid_deadlines,
    };

    #[path = "file_updates.rs"]
    mod updates;
    pub use updates::{ack, retry, update_job};
}

// ============================== THE SUITE MACRO ================================== //
/// Emits one `mod` per group; `disk` cases take `($tmp, $make)` and `mem` cases `($make)`.
macro_rules! queue_suite_emit {
    (
        $make:expr, $tmp:literal,
        $(
            $group:ident {
                disk: [$($disk:ident),* $(,)?],
                mem: [$($mem:ident),* $(,)?] $(,)?
            }
        ),* $(,)?
    ) => {
        $(
            mod $group {
                use super::*;

                $(
                    #[tokio::test]
                    async fn $disk() {
                        $crate::queue::file::cases::$group::$disk($tmp, $make).await;
                    }
                )*
                $(
                    #[tokio::test]
                    async fn $mem() {
                        $crate::queue::file::cases::$group::$mem($make).await;
                    }
                )*
            }
        )*
    };
}
pub(crate) use queue_suite_emit;

/// Runs the generic queue suite for one job type; invoke once per worker's test file.
macro_rules! queue_suite {
    ($make:expr, $tmp:literal) => {
        $crate::queue::file::queue_suite_emit! {
            $make, $tmp,
            from_snapshot {
                disk: [
                    empty_loads_empty_queue,
                    loads_an_over_capacity_backlog,
                    missing_optionals_default,
                ],
                mem: [],
            },
            enqueue {
                disk: [
                    persists,
                    rejection_does_not_persist,
                    persist_failure_is_swallowed,
                ],
                mem: [
                    appends_in_fifo_order,
                    duplicate_jobs_are_both_queued,
                    starts_at_zero_attempts,
                    capacity_rejects_duplicate_job,
                    rejects_with_queue_full_err,
                ],
            },
            durable {
                disk: [persists_under_the_returned_id, persist_failure_rolls_back],
                mem: [],
            },
            iter {
                disk: [],
                mem: [yields_in_order_read_only],
            },
            next_ready {
                disk: [keeps_entry_on_disk_until_ack],
                mem: [skips_waiting_entries, is_none_when_empty],
            },
            ack {
                disk: [persist_failure_still_acks],
                mem: [unknown_id_is_ignored, one_duplicate_leaves_the_other],
            },
            update_job {
                disk: [persists],
                mem: [replaces_the_job_in_place, unknown_id_errs],
            },
            retry {
                disk: [order_survives_a_reload, attempt_state_survives_reload],
                mem: [
                    rotates_to_the_tail,
                    is_not_capacity_gated,
                    unknown_id_is_ignored,
                ],
            },
            count_ready {
                disk: [],
                mem: [counts_only_ready_entries],
            },
            next_attempt {
                disk: [],
                mem: [
                    is_empty_when_empty,
                    returns_the_ready_entry,
                    waits_for_earliest_deadline,
                    pulls_in_deadline_past_horizon,
                ],
            },
            reset_invalid_deadlines {
                disk: [persists],
                mem: [
                    pulls_back_only_past_horizon,
                    is_a_noop_when_all_inside,
                ],
            },
            earliest_next_attempt {
                disk: [],
                mem: [returns_the_minimum],
            },
            durability {
                disk: [persist_keeps_in_flight_entry],
                mem: [],
            },
        }
    };
}
pub(crate) use queue_suite;
