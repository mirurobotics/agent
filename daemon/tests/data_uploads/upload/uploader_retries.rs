// internal crates
use super::*;

#[test]
fn default_options_retry_for_hours() {
    let options = UploaderOptions::default();
    assert_eq!(options.retry.attempts, 30);
    assert_eq!(options.retry.backoff.max_secs, 3600);
}

#[tokio::test]
async fn failed_upload_moves_on_to_next_job() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    let (release_tx, release_rx) = oneshot::channel();
    mock.push_step(MockStep::Hang(release_rx));
    mock.push_step(MockStep::Ok);
    mock.push_step(MockStep::Ok);
    let clocked = spawn_with_test_clock(mock.clone(), UploaderOptions::default());
    let uploader = clocked.actor.handle;
    let job_a = make_job("a.log");
    let job_b = make_job("b.log");

    timed(uploader.enqueue(job_a.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    timed(uploader.enqueue(job_b.clone())).await.unwrap();
    release_tx.send(scripted_err()).unwrap();
    for _ in 0..2 {
        timed(started_rx.recv()).await.unwrap();
    }

    timed(uploader.shutdown()).await.unwrap();
    timed(clocked.actor.worker_task).await.unwrap();
    assert_eq!(
        mock.recorded_calls(),
        vec![job_a.clone(), job_b, job_a],
        "B was queued during A's attempt, so it should run before A's requeue"
    );
}

#[tokio::test]
async fn attempt_cap_drops_job() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    for _ in 0..3 {
        mock.push_step(MockStep::Err);
    }
    mock.push_step(MockStep::Ok);
    let options = UploaderOptions {
        retry: RetryPolicy {
            attempts: 3,
            ..RetryPolicy::default()
        },
        ..UploaderOptions::default()
    };
    let clocked = spawn_with_test_clock(mock.clone(), options);
    let uploader = clocked.actor.handle;
    let job_a = make_job("a.log");
    let job_b = make_job("b.log");

    timed(uploader.enqueue(job_a.clone())).await.unwrap();
    for _ in 0..3 {
        timed(started_rx.recv()).await.unwrap();
    }

    timed(uploader.enqueue(job_b.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    assert_eq!(timed(uploader.len()).await.unwrap(), 0);

    timed(uploader.shutdown()).await.unwrap();
    timed(clocked.actor.worker_task).await.unwrap();
    let expected = vec![job_a.clone(), job_a.clone(), job_a, job_b];
    assert_eq!(mock.recorded_calls(), expected);
}

#[tokio::test]
async fn terminal_failure_drops_job_without_requeue() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::TerminalErr);
    mock.push_step(MockStep::Ok);
    let uploader_actor = spawn_uploader(mock.clone());
    let uploader = uploader_actor.handle;
    let job_a = make_job("a.log");
    let job_b = make_job("b.log");

    timed(uploader.enqueue(job_a.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    timed(uploader.enqueue(job_b.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();

    assert_eq!(timed(uploader.len()).await.unwrap(), 0);

    timed(uploader.shutdown()).await.unwrap();
    timed(uploader_actor.worker_task).await.unwrap();
    assert_eq!(mock.recorded_calls(), vec![job_a, job_b]);
}

#[tokio::test]
async fn retry_backoff_follows_expected_sequence() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    for _ in 0..4 {
        mock.push_step(MockStep::Err);
    }
    mock.push_step(MockStep::Ok);
    let options = UploaderOptions {
        retry: RetryPolicy {
            attempts: 5,
            backoff: miru_daemon::cooldown::Backoff {
                base_secs: 1,
                growth_factor: 2,
                max_secs: 4,
            },
            ..RetryPolicy::default()
        },
        ..UploaderOptions::default()
    };
    let clocked = spawn_with_test_clock(mock.clone(), options);
    let uploader = clocked.actor.handle;

    timed(uploader.enqueue(make_job("a.log"))).await.unwrap();
    for _ in 0..5 {
        timed(started_rx.recv()).await.unwrap();
    }

    timed(uploader.shutdown()).await.unwrap();
    timed(clocked.actor.worker_task).await.unwrap();
    let expected = vec![
        Duration::from_secs(1),
        Duration::from_secs(2),
        Duration::from_secs(4),
        Duration::from_secs(4),
    ];
    assert_eq!(*clocked.sleeps.lock().unwrap(), expected);
}

#[tokio::test(start_paused = true)]
async fn long_failures_do_not_consume_attempt_budget() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    let uncounted = Duration::from_secs(30 * 60);
    let counted = uncounted - Duration::from_secs(1);
    let runs = [uncounted, uncounted, counted];
    let mut releases = Vec::new();
    for _ in runs {
        let (release_tx, release_rx) = oneshot::channel();
        mock.push_step(MockStep::Hang(release_rx));
        releases.push(release_tx);
    }
    mock.push_step(MockStep::Ok);
    let options = UploaderOptions {
        retry: RetryPolicy {
            attempts: 1,
            ..RetryPolicy::default()
        },
        ..UploaderOptions::default()
    };
    let clocked = spawn_with_test_clock(mock.clone(), options);
    let uploader = clocked.actor.handle;
    let job_a = make_job("a.log");
    let job_b = make_job("b.log");

    timed(uploader.enqueue(job_a.clone())).await.unwrap();
    for (ran_for, release_tx) in runs.into_iter().zip(releases) {
        timed(started_rx.recv()).await.unwrap();
        tokio::time::advance(ran_for).await;
        release_tx.send(scripted_err()).unwrap();
    }

    timed(uploader.enqueue(job_b.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    assert_eq!(timed(uploader.len()).await.unwrap(), 0);

    timed(uploader.shutdown()).await.unwrap();
    timed(clocked.actor.worker_task).await.unwrap();
    let expected = vec![job_a.clone(), job_a.clone(), job_a, job_b];
    assert_eq!(mock.recorded_calls(), expected);
}

#[tokio::test]
async fn counted_failure_past_max_job_age_drops_job() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::Err);
    mock.push_step(MockStep::Ok);
    let clocked = spawn_with_test_clock(mock.clone(), UploaderOptions::default());
    let uploader = clocked.actor.handle;
    let mut job_a = make_job("a.log");
    job_a.first_observed_at = Utc::now() - TimeDelta::days(8);
    let job_b = make_job("b.log");

    timed(uploader.enqueue(job_a.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();

    timed(uploader.enqueue(job_b.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    assert_eq!(timed(uploader.len()).await.unwrap(), 0);

    timed(uploader.shutdown()).await.unwrap();
    timed(clocked.actor.worker_task).await.unwrap();
    assert_eq!(mock.recorded_calls(), vec![job_a, job_b]);
}
