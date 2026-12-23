// internal crates
use super::*;

#[tokio::test]
async fn deadline_past_max_backoff_pulled_back_before_sleep() {
    let dir = test_dirs::temp("uploader_stranded").unwrap();
    let path = dir.to_dir().file("upload_queue.json");
    seed(&path, Utc::now() + TimeDelta::hours(48)).await;
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::Ok);

    let (uploader, handle, sleeps) = spawn_persisted_with_clock(mock.clone(), open(&path).await);

    timed(started_rx.recv()).await.unwrap();
    assert_eq!(
        *sleeps.lock().unwrap(),
        vec![Duration::from_secs(3600)],
        "the stranded deadline should have been pulled back to the horizon"
    );

    timed(uploader.shutdown()).await.unwrap();
    timed(handle).await.unwrap();
}

#[tokio::test]
async fn a_deadline_inside_the_max_backoff_is_left_alone() {
    let dir = test_dirs::temp("uploader_backoff_kept").unwrap();
    let path = dir.to_dir().file("upload_queue.json");
    seed(&path, Utc::now() + TimeDelta::seconds(60)).await;
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::Ok);

    let (uploader, handle, sleeps) = spawn_persisted_with_clock(mock.clone(), open(&path).await);

    timed(started_rx.recv()).await.unwrap();
    let waited = sleeps.lock().unwrap().first().copied().unwrap();
    assert!(
        waited <= Duration::from_secs(60),
        "an in-range backoff must be honored, waited {waited:?}"
    );

    timed(uploader.shutdown()).await.unwrap();
    timed(handle).await.unwrap();
}

async fn seed(path: &File, deadline: DateTime<Utc>) -> Job {
    let job = make_job("stranded.log");
    let mut snapshot = open(path).await;
    snapshot
        .patch(QueueSnapshot {
            entries: vec![QueueEntry {
                id: uuid::Uuid::new_v4(),
                job: job.clone(),
                attempts: 1,
                next_attempt_at: Some(deadline),
            }],
        })
        .await
        .unwrap();
    job
}
