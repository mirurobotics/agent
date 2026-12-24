// internal crates
use super::*;

#[tokio::test]
async fn confirmed_required_upload_enqueues_a_delete_job() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::Ok);
    let deleter = MockDeleter::new();
    let clocked = spawn_with_deleter(
        mock.clone(),
        deleter.clone(),
        UploaderOptions::default(),
        None,
    );
    let uploader = clocked.actor.handle;
    let mut job = make_job("a.log");
    job.retention = required(300);

    timed(uploader.enqueue(job.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    await_drained(&uploader).await;

    timed(uploader.shutdown()).await.unwrap();
    timed(clocked.actor.worker_task).await.unwrap();
    let confirmed_at = *clocked.clock.lock().unwrap();
    assert_eq!(
        deleter.recorded_calls(),
        [expected_delete_job(&job, confirmed_at)]
    );
}

// TTL counts from eligibility (the confirm instant), not from the
// scan-time observation: a retried upload's delete job is stamped with
// the clock as of the confirming attempt, after the backoff advanced it.
#[tokio::test]
async fn retried_upload_enqueues_once_at_confirm_time() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::Err);
    mock.push_step(MockStep::Ok);
    let deleter = MockDeleter::new();
    let clocked = spawn_with_deleter(
        mock.clone(),
        deleter.clone(),
        UploaderOptions {
            retry: RetryPolicy {
                backoff: miru_daemon::cooldown::Backoff {
                    base_secs: 1,
                    growth_factor: 2,
                    max_secs: 4,
                },
                ..RetryPolicy::default()
            },
            ..UploaderOptions::default()
        },
        None,
    );
    let uploader = clocked.actor.handle;
    let mut job = make_job("a.log");
    job.retention = required(300);

    timed(uploader.enqueue(job.clone())).await.unwrap();
    for _ in 0..2 {
        timed(started_rx.recv()).await.unwrap();
    }
    await_drained(&uploader).await;

    timed(uploader.shutdown()).await.unwrap();
    timed(clocked.actor.worker_task).await.unwrap();
    assert_eq!(
        *clocked.sleeps.lock().unwrap(),
        vec![Duration::from_secs(1)]
    );
    let confirmed_at = *clocked.clock.lock().unwrap();
    assert_eq!(
        deleter.recorded_calls(),
        [expected_delete_job(&job, confirmed_at)]
    );
}

// require_upload: false files were already enqueued at stability by the
// retention sink, so the confirm path must not book a second delete job.
#[tokio::test]
async fn unrequired_retention_enqueues_nothing() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::Ok);
    let deleter = MockDeleter::new();
    let clocked = spawn_with_deleter(
        mock.clone(),
        deleter.clone(),
        UploaderOptions::default(),
        None,
    );
    let uploader = clocked.actor.handle;
    let mut job = make_job("a.log");
    job.retention = Some(FileRuleRetention {
        require_upload: Some(false),
        ttl_secs: 300,
    });

    timed(uploader.enqueue(job.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    await_drained(&uploader).await;

    timed(uploader.shutdown()).await.unwrap();
    timed(clocked.actor.worker_task).await.unwrap();
    assert_eq!(deleter.recorded_calls(), []);
}

#[tokio::test]
async fn absent_retention_enqueues_nothing() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::Ok);
    let deleter = MockDeleter::new();
    let clocked = spawn_with_deleter(
        mock.clone(),
        deleter.clone(),
        UploaderOptions::default(),
        None,
    );
    let uploader = clocked.actor.handle;

    timed(uploader.enqueue(make_job("a.log"))).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    await_drained(&uploader).await;

    timed(uploader.shutdown()).await.unwrap();
    timed(clocked.actor.worker_task).await.unwrap();
    assert_eq!(deleter.recorded_calls(), []);
}

// a terminal failure never confirms, so it must never produce a delete
// job no matter what the retention says.
#[tokio::test]
async fn terminal_failure_enqueues_nothing() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::TerminalErr);
    let deleter = MockDeleter::new();
    let clocked = spawn_with_deleter(
        mock.clone(),
        deleter.clone(),
        UploaderOptions::default(),
        None,
    );
    let uploader = clocked.actor.handle;
    let mut job = make_job("a.log");
    job.retention = required(0);

    timed(uploader.enqueue(job)).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    await_drained(&uploader).await;

    timed(uploader.shutdown()).await.unwrap();
    timed(clocked.actor.worker_task).await.unwrap();
    assert_eq!(deleter.recorded_calls(), []);
}

// enqueue failures are swallowed: the upload is already durably
// confirmed, so a dead deleter must not fail the attempt or the worker.
#[tokio::test]
async fn enqueue_failure_is_swallowed_and_worker_continues() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::Ok);
    mock.push_step(MockStep::Ok);
    let deleter = MockDeleter::new();
    deleter.push_step(DeleterStep::Err);
    let clocked = spawn_with_deleter(
        mock.clone(),
        deleter.clone(),
        UploaderOptions::default(),
        None,
    );
    let uploader = clocked.actor.handle;
    let mut job_a = make_job("a.log");
    job_a.retention = required(60);
    let mut job_b = make_job("b.log");
    job_b.retention = required(60);

    timed(uploader.enqueue(job_a.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    timed(uploader.enqueue(job_b.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    await_drained(&uploader).await;

    timed(uploader.shutdown()).await.unwrap();
    timed(clocked.actor.worker_task).await.unwrap();
    assert_eq!(mock.recorded_calls(), vec![job_a.clone(), job_b.clone()]);
    let confirmed_at = *clocked.clock.lock().unwrap();
    assert_eq!(
        deleter.recorded_calls(),
        [
            expected_delete_job(&job_a, confirmed_at),
            expected_delete_job(&job_b, confirmed_at),
        ]
    );
}

fn required(ttl_secs: u64) -> Option<FileRuleRetention> {
    Some(FileRuleRetention {
        require_upload: Some(true),
        ttl_secs,
    })
}

fn expected_delete_job(job: &Job, confirmed_at: DateTime<Utc>) -> DeleteJob {
    DeleteJob {
        file: job.file.clone(),
        size: job.size,
        digest: job.digest.clone(),
        mtime: job.mtime,
        first_observed_at: job.first_observed_at,
        last_observed_at: confirmed_at,
        ttl_secs: job.retention.as_ref().unwrap().ttl_secs,
        file_rule_id: job.file_rule_id.clone(),
        deployment_id: job.deployment_id.clone(),
    }
}
