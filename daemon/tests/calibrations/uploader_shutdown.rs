// internal crates
use super::*;

#[tokio::test]
async fn shutdown_mid_upload_keeps_the_report_for_replay() {
    let mut harness = Harness::new();
    let (_hold, hang) = oneshot::channel();
    harness.sender.push(Step::Hang(hang));
    harness.spawn().await;
    harness.report("a").await;
    harness.await_started().await;

    harness.stop().await;

    assert_eq!(harness.queued_on_disk().await, 1);
    harness.spawn().await;
    harness.await_drained(&["a", "a"]).await;
    let id = report("a").metadata.report_id;
    assert_eq!(
        harness.sender.report_ids(),
        [id, id],
        "a resend should keep its report_id so the control plane records it once"
    );
}

#[tokio::test]
async fn shutdown_during_a_backoff() {
    let mut harness = Harness::new();
    harness.sender.push(Step::Server);
    harness.spawn().await;
    harness.report("a").await;
    harness.await_sleep().await;

    harness.stop().await;

    assert_eq!(harness.queued_on_disk().await, 1);
}

#[tokio::test]
async fn dropping_every_handle_stops_the_uploader() {
    let mut harness = Harness::new();
    harness.spawn().await;

    harness.uploader = None;

    guard(harness.handle.take().unwrap()).await.unwrap();
}

#[tokio::test]
async fn commands_after_shutdown_fail() {
    let mut harness = Harness::new();
    harness.spawn().await;
    harness.stop().await;

    let err = harness.uploader().report(report("a")).await.unwrap_err();

    assert!(
        matches!(err, CalibrationsErr::SendActorMessageErr(_)),
        "{err:?}"
    );
}

#[tokio::test]
async fn a_caller_giving_up_does_not_stop_the_uploader() {
    let mut harness = Harness::new();
    harness.spawn().await;

    assert!(
        harness
            .uploader()
            .num_queued_uploads()
            .now_or_never()
            .is_none(),
        "one poll should send the command without waiting for its reply"
    );

    harness.report("a").await;
    harness.await_drained(&["a"]).await;
}

#[tokio::test]
async fn a_command_queued_behind_shutdown_fails() {
    let mut harness = Harness::new();
    harness.spawn().await;

    let uploader = harness.uploader();
    let (stopped, enqueued) = tokio::join!(uploader.shutdown(), uploader.report(report("a")));

    stopped.unwrap();
    let err = enqueued.unwrap_err();
    assert!(
        matches!(err, CalibrationsErr::ReceiveActorMessageErr(_)),
        "{err:?}"
    );
    guard(harness.handle.take().unwrap()).await.unwrap();
    assert_eq!(harness.queued_on_disk().await, 0);
}
