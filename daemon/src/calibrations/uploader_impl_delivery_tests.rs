// internal crates
use crate::calibrations::uploader_impl::tests::*;
use miru_daemon::calibrations::CalibrationsErr;

#[tokio::test]
async fn stores_metadata_in_queue_and_data_in_report_file() {
    let fixture = Fixture::new();
    let mut uploader = fixture.uploader().await;

    let id = uploader.enqueue_report(&report("a")).await.unwrap();

    let entry = QueueEntry {
        id,
        job: Job::Report(report("a").metadata),
        attempts: 0,
        next_attempt_at: None,
    };
    assert_eq!(fixture.queued_on_disk().await, [entry]);
    let data = files::read_string(&fixture.report_file(id)).await.unwrap();
    assert_eq!(data, report("a").data);
}

#[tokio::test]
async fn queues_an_invalidation_without_a_report_file() {
    let fixture = Fixture::new();
    let mut uploader = fixture.uploader().await;
    let invalidation = invalidation_at(received_at());

    let id = uploader
        .enqueue_invalidation(invalidation.clone())
        .await
        .unwrap();

    let job = Job::Invalidation(invalidation);
    let entry = QueueEntry {
        id,
        job,
        attempts: 0,
        next_attempt_at: None,
    };
    assert_eq!(fixture.queued_on_disk().await, [entry]);
    assert!(!fixture.report_file(id).exists());
}

#[tokio::test]
async fn an_oversized_report_is_rejected_and_writes_nothing() {
    let fixture = Fixture::new();
    let options = UploaderOptions {
        max_report_bytes: 100,
        ..UploaderOptions::default()
    };
    let mut uploader = fixture.uploader_with(options).await;
    let mut big = report("arm");
    big.data = "x".repeat(200);

    let err = uploader.enqueue_report(&big).await.unwrap_err();

    assert!(matches!(err, CalibrationsErr::TooLargeErr(_)), "{err:?}");
    assert_eq!(uploader.len(), 0);
    assert!(!fixture.layout.reports().exists());
}

#[tokio::test]
async fn a_full_queue_rejects_a_report_keeping_what_it_has() {
    let fixture = Fixture::new();
    let options = UploaderOptions {
        capacity: 1,
        ..UploaderOptions::default()
    };
    let mut uploader = fixture.uploader_with(options).await;
    uploader.enqueue_report(&report("a")).await.unwrap();

    let err = uploader.enqueue_report(&report("b")).await.unwrap_err();

    assert!(matches!(err, CalibrationsErr::QueueFullErr(_)), "{err:?}");
    assert_eq!(uploader.len(), 1);
}

#[tokio::test]
async fn a_queue_write_failure_queues_nothing() {
    let fixture = Fixture::new();
    let mut uploader = fixture.uploader().await;
    files::delete(&fixture.layout.queue()).await.unwrap();
    let blocker = fixture.layout.root.subdir("queue.json");
    files::write_string(&blocker.file("x"), "x", WriteOptions::OVERWRITE_ATOMIC)
        .await
        .unwrap();

    let err = uploader.enqueue_report(&report("a")).await.unwrap_err();

    assert!(matches!(err, CalibrationsErr::FileSysErr(_)), "{err:?}");
    assert_eq!(uploader.len(), 0);
    assert!(!fixture.layout.reports().exists());
}

#[tokio::test]
async fn a_report_file_write_failure_queues_nothing() {
    let fixture = Fixture::new();
    let blocker = File::new(fixture.layout.reports().path().clone());
    files::write_string(&blocker, "x", WriteOptions::OVERWRITE_ATOMIC)
        .await
        .unwrap();
    let mut uploader = fixture.uploader().await;

    let err = uploader.enqueue_report(&report("a")).await.unwrap_err();

    assert!(matches!(err, CalibrationsErr::FileSysErr(_)), "{err:?}");
    assert_eq!(uploader.len(), 0);
}

#[tokio::test]
async fn every_attempt_sends_the_reports_own_report_id() {
    let fixture = Fixture::new();
    fixture.sender.push(Step::Server);
    let mut uploader = fixture.uploader().await;
    let report = report("a");
    let id = report.metadata.report_id;
    uploader.enqueue_report(&report).await.unwrap();

    run_next_attempt(&mut uploader).await;
    fixture.advance_secs(10);
    run_next_attempt(&mut uploader).await;

    assert_eq!(fixture.sender.report_ids(), [id, id]);
}

#[tokio::test]
async fn a_report_whose_file_is_missing_is_dropped() {
    let fixture = Fixture::new();
    let ids = preloaded(&fixture, &["a"]).await;
    files::delete(&fixture.report_file(ids[0])).await.unwrap();
    let mut uploader = fixture.uploader().await;

    run_next_attempt(&mut uploader).await;

    assert!(fixture.sent().is_empty());
    assert_empty(&mut uploader).await;
}

#[tokio::test]
async fn an_unreadable_report_is_dropped_without_sending() {
    let fixture = Fixture::new();
    let ids = preloaded(&fixture, &["a"]).await;
    files::write_bytes(
        &fixture.report_file(ids[0]),
        &[0xff, 0xfe],
        WriteOptions::OVERWRITE_ATOMIC,
    )
    .await
    .unwrap();
    let mut uploader = fixture.uploader().await;

    run_next_attempt(&mut uploader).await;

    assert!(fixture.sent().is_empty());
    assert_empty(&mut uploader).await;
    assert!(!fixture.report_file(ids[0]).exists());
}

#[tokio::test]
async fn a_read_error_is_retried() {
    let fixture = Fixture::new();
    let ids = preloaded(&fixture, &["a"]).await;
    files::delete(&fixture.report_file(ids[0])).await.unwrap();
    let dir = fixture.layout.reports().subdir(ids[0].to_string());
    dirs::create(&dir).await.unwrap();
    let mut uploader = fixture.uploader().await;

    run_next_attempt(&mut uploader).await;

    assert!(fixture.sent().is_empty());
    assert_backoff(&mut uploader, 10).await;
}

#[tokio::test]
async fn an_invalidation_is_sent_as_one_and_dequeued() {
    let fixture = Fixture::new();
    let mut uploader = fixture.uploader().await;
    let invalidation = invalidation_at(received_at());
    uploader
        .enqueue_invalidation(invalidation.clone())
        .await
        .unwrap();

    run_next_attempt(&mut uploader).await;

    assert_eq!(fixture.sender.invalidations(), [invalidation]);
    assert!(fixture.sent().is_empty());
    assert_empty(&mut uploader).await;
}

#[tokio::test]
async fn an_invalidation_of_an_unrecorded_report_is_retried() {
    let fixture = Fixture::new();
    fixture.sender.push(Step::NotRecorded);
    fixture.sender.push(Step::NotRecorded);
    let mut uploader = fixture.uploader().await;
    uploader
        .enqueue_invalidation(invalidation_at(received_at()))
        .await
        .unwrap();

    run_next_attempt(&mut uploader).await;
    fixture.advance_secs(10);
    run_next_attempt(&mut uploader).await;

    assert_backoff(&mut uploader, 20).await;
}

#[tokio::test]
async fn a_sent_report_is_dequeued_and_its_file_deleted() {
    let fixture = Fixture::new();
    let mut uploader = fixture.uploader().await;
    let id = uploader.enqueue_report(&report("a")).await.unwrap();

    run_next_attempt(&mut uploader).await;

    assert!(fixture.queued_on_disk().await.is_empty());
    assert!(!fixture.report_file(id).exists());
}

#[tokio::test]
async fn a_report_with_an_undeletable_file_is_dequeued() {
    let fixture = Fixture::new();
    let ids = preloaded(&fixture, &["a"]).await;
    let mut uploader = fixture.uploader().await;
    let entry = QueueEntry {
        id: ids[0],
        job: Job::Report(report("a").metadata),
        attempts: 0,
        next_attempt_at: None,
    };
    files::delete(&fixture.report_file(ids[0])).await.unwrap();
    dirs::create(&fixture.layout.reports().subdir(ids[0].to_string()))
        .await
        .unwrap();

    uploader.finish_attempt(entry, Ok(())).await;

    assert!(fixture.queued_on_disk().await.is_empty());
}
