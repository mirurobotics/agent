// internal crates
use super::*;
use crate::test_utils::filesys::access::make_read_only;
use miru_daemon::calibrations::Invalidation;

#[tokio::test]
async fn an_invalidation_is_stored_and_uploaded() {
    let mut harness = Harness::new();
    harness.spawn().await;
    harness.report("a").await;
    harness.await_drained(&["a"]).await;
    let report_id = report("a").metadata.report_id;

    invalidate(&harness, report_id).await.unwrap();

    let invalidated = ReportMetadata {
        invalidated_at: Some(invalidated_at()),
        ..report("a").metadata
    };
    assert_eq!(harness.latest_entries().await, [invalidated]);
    eventually(|| async {
        harness.sender.invalidations() == [invalidation(report_id)]
            && harness.num_queued_uploads().await == 0
    })
    .await;
}

#[tokio::test]
async fn an_invalidation_of_a_non_entry_is_still_uploaded() {
    let mut harness = Harness::new();
    harness.spawn().await;
    harness.report("a").await;
    harness.await_drained(&["a"]).await;
    let report_id = Uuid::new_v4();

    invalidate(&harness, report_id).await.unwrap();

    assert_eq!(harness.latest_entries().await, [report("a").metadata]);
    eventually(|| async { harness.sender.invalidations() == [invalidation(report_id)] }).await;
}

#[tokio::test]
async fn a_full_queue_leaves_the_entry_valid() {
    let mut harness = Harness::new();
    let (_hold, hang) = oneshot::channel();
    harness.sender.push(Step::Hang(hang));
    let options = UploaderOptions {
        capacity: 1,
        ..UploaderOptions::default()
    };
    harness.spawn_with(options).await;
    harness.report("a").await;

    let err = invalidate(&harness, report("a").metadata.report_id)
        .await
        .unwrap_err();

    assert!(matches!(err, CalibrationsErr::QueueFullErr(_)), "{err:?}");
    assert_eq!(harness.latest_entries().await, [report("a").metadata]);
}

#[tokio::test]
async fn a_failed_store_write_keeps_the_invalidation_queued() {
    let mut harness = Harness::new();
    harness.spawn().await;
    harness.report("a").await;
    harness.await_drained(&["a"]).await;
    let report_id = report("a").metadata.report_id;
    let _read_only = make_read_only(&harness.latest_layout.root);

    let err = invalidate(&harness, report_id).await.unwrap_err();

    assert!(matches!(err, CalibrationsErr::FileSysErr(_)), "{err:?}");
    assert_eq!(harness.latest_entries().await, [report("a").metadata]);
    eventually(|| async { harness.sender.invalidations() == [invalidation(report_id)] }).await;
}

async fn invalidate(harness: &Harness, report_id: Uuid) -> Result<(), CalibrationsErr> {
    guard(harness.uploader().invalidate(invalidation(report_id))).await
}

fn invalidation(report_id: Uuid) -> Invalidation {
    Invalidation {
        report_id,
        invalidated_at: invalidated_at(),
        reason: "power cycle".to_string(),
    }
}

fn invalidated_at() -> DateTime<Utc> {
    received_at() + TimeDelta::hours(1)
}
