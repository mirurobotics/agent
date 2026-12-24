// internal crates
use super::*;

#[tokio::test]
async fn shutdown_during_in_flight_upload_returns_promptly() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    let (release_tx, release_rx) = oneshot::channel();
    mock.push_step(MockStep::Hang(release_rx));
    let uploader_actor = spawn_uploader(mock.clone());
    let uploader = uploader_actor.handle;

    timed(uploader.enqueue(make_job("a.log"))).await.unwrap();
    timed(started_rx.recv()).await.unwrap();

    timeout(Duration::from_secs(1), uploader.shutdown())
        .await
        .expect("shutdown timed out awaiting the in-flight upload")
        .unwrap();
    timed(uploader_actor.worker_task).await.unwrap();
    drop(release_tx);
}

#[tokio::test]
async fn shutdown_during_backoff_sleep_returns_promptly() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::Err);
    let uploader_actor = Uploader::spawn(
        16,
        mock.clone(),
        MockDeleter::new(),
        UploaderOptions::default(),
        None,
        |_: Duration| std::future::pending::<()>(),
        Utc::now,
    )
    .unwrap();
    let uploader = uploader_actor.handle;

    timed(uploader.enqueue(make_job("a.log"))).await.unwrap();
    timed(started_rx.recv()).await.unwrap();

    timeout(Duration::from_secs(1), uploader.shutdown())
        .await
        .expect("shutdown timed out awaiting the backoff sleep")
        .unwrap();
    timed(uploader_actor.worker_task).await.unwrap();
}

#[tokio::test]
async fn worker_exits_when_handles_dropped_during_idle_wait() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::Err);
    let uploader_actor = spawn_frozen(mock.clone(), UploaderOptions::default());
    let uploader = uploader_actor.handle;

    timed(uploader.enqueue(make_job("a.log"))).await.unwrap();
    timed(started_rx.recv()).await.unwrap();

    drop(uploader);
    timed(uploader_actor.worker_task).await.unwrap();
}

#[tokio::test]
async fn enqueue_after_shutdown_returns_send_err() {
    let (mock, _started_rx) = MockUploadExecutor::new();
    let uploader_actor = spawn_uploader(mock.clone());
    let uploader = uploader_actor.handle;

    timed(uploader.shutdown()).await.unwrap();
    timed(uploader_actor.worker_task).await.unwrap();

    let result = timed(uploader.enqueue(make_job("a.log"))).await;
    assert!(
        matches!(result, Err(UploadErr::SendActorMessageErr(_))),
        "expected SendActorMessageErr, got: {result:?}"
    );
    assert!(!result.unwrap_err().is_terminal());
}

#[tokio::test]
async fn len_after_shutdown_returns_send_err() {
    let (mock, _started_rx) = MockUploadExecutor::new();
    let uploader_actor = spawn_uploader(mock.clone());
    let uploader = uploader_actor.handle;

    timed(uploader.shutdown()).await.unwrap();
    timed(uploader_actor.worker_task).await.unwrap();

    let result = timed(uploader.len()).await;
    assert!(
        matches!(result, Err(UploadErr::SendActorMessageErr(_))),
        "expected SendActorMessageErr, got: {result:?}"
    );
}

#[tokio::test]
async fn command_pending_at_shutdown_returns_receive_err() {
    let (mock, _started_rx) = MockUploadExecutor::new();
    let uploader_actor = spawn_uploader(mock.clone());
    let uploader = uploader_actor.handle;

    let mut shutdown_fut = Box::pin(uploader.shutdown());
    std::future::poll_fn(|context| {
        assert!(shutdown_fut.as_mut().poll(context).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
    drop(shutdown_fut);

    let result = timed(uploader.len()).await;
    assert!(
        matches!(result, Err(UploadErr::ReceiveActorMessageErr(_))),
        "expected ReceiveActorMessageErr, got: {result:?}"
    );
    timed(uploader_actor.worker_task).await.unwrap();
}

#[tokio::test]
async fn shutdown_after_worker_exit_returns_send_err() {
    let (mock, _started_rx) = MockUploadExecutor::new();
    let uploader_actor = spawn_uploader(mock.clone());
    let uploader = uploader_actor.handle;

    timed(uploader.shutdown()).await.unwrap();
    timed(uploader_actor.worker_task).await.unwrap();

    let result = timed(uploader.shutdown()).await;
    assert!(
        matches!(result, Err(UploadErr::SendActorMessageErr(_))),
        "expected SendActorMessageErr, got: {result:?}"
    );
}

#[tokio::test]
async fn worker_exits_when_all_handles_dropped() {
    let (mock, _started_rx) = MockUploadExecutor::new();
    let uploader_actor = spawn_uploader(mock.clone());
    let uploader = uploader_actor.handle;

    drop(uploader);
    timed(uploader_actor.worker_task).await.unwrap();
}

#[tokio::test]
async fn worker_exits_when_handles_dropped_mid_upload() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    let (release_tx, release_rx) = oneshot::channel();
    mock.push_step(MockStep::Hang(release_rx));
    let uploader_actor = spawn_uploader(mock.clone());
    let uploader = uploader_actor.handle;

    timed(uploader.enqueue(make_job("a.log"))).await.unwrap();
    timed(started_rx.recv()).await.unwrap();

    drop(uploader);
    timed(uploader_actor.worker_task).await.unwrap();
    drop(release_tx);
}
