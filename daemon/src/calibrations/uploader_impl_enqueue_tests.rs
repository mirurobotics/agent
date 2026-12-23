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
