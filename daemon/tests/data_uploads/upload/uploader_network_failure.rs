// internal crates
use super::*;

#[tokio::test]
async fn network_failures_never_drop_job() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    for _ in 0..6 {
        mock.push_step(MockStep::NetworkErr);
    }
    mock.push_step(MockStep::Ok);
    let options = UploaderOptions {
        retry: RetryPolicy {
            attempts: 3,
            ..RetryPolicy::default()
        },
        ..UploaderOptions::default()
    };
    let (uploader, handle, _sleeps) = spawn_with_test_clock(mock.clone(), options);
    let job = make_job("a.log");

    timed(uploader.enqueue(job.clone())).await.unwrap();
    for _ in 0..7 {
        timed(started_rx.recv()).await.unwrap();
    }
    assert_eq!(timed(uploader.len()).await.unwrap(), 0);

    timed(uploader.shutdown()).await.unwrap();
    timed(handle).await.unwrap();
    assert_eq!(mock.recorded_calls(), vec![job; 7]);
}

#[tokio::test]
async fn network_failure_uses_flat_cooldown() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::NetworkErr);
    mock.push_step(MockStep::NetworkErr);
    mock.push_step(MockStep::Ok);
    let options = UploaderOptions {
        retry: RetryPolicy {
            backoff: miru_daemon::cooldown::Backoff {
                base_secs: 1,
                growth_factor: 2,
                max_secs: 30,
            },
            ..RetryPolicy::default()
        },
        ..UploaderOptions::default()
    };
    let (uploader, handle, sleeps) = spawn_with_test_clock(mock.clone(), options);

    timed(uploader.enqueue(make_job("a.log"))).await.unwrap();
    for _ in 0..3 {
        timed(started_rx.recv()).await.unwrap();
    }

    timed(uploader.shutdown()).await.unwrap();
    timed(handle).await.unwrap();
    assert_eq!(
        *sleeps.lock().unwrap(),
        vec![Duration::from_secs(1), Duration::from_secs(1)],
        "a network failure should wait the flat base period, not [1s, 2s]"
    );
}

#[tokio::test]
async fn network_failure_requeues_at_tail() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    let (release_tx, release_rx) = oneshot::channel();
    mock.push_step(MockStep::Hang(release_rx));
    mock.push_step(MockStep::Ok);
    mock.push_step(MockStep::Ok);
    let (uploader, handle, _sleeps) =
        spawn_with_test_clock(mock.clone(), UploaderOptions::default());
    let job_a = make_job("a.log");
    let job_b = make_job("b.log");

    timed(uploader.enqueue(job_a.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    timed(uploader.enqueue(job_b.clone())).await.unwrap();
    release_tx.send(scripted_network_err()).unwrap();
    for _ in 0..2 {
        timed(started_rx.recv()).await.unwrap();
    }

    timed(uploader.shutdown()).await.unwrap();
    timed(handle).await.unwrap();
    assert_eq!(
        mock.recorded_calls(),
        vec![job_a.clone(), job_b, job_a],
        "B was queued during A's attempt, so it should run before A's requeue"
    );
}

fn scripted_network_err() -> Result<(), UploadErr> {
    Err(UploadErr::ExecutorErr(ExecutorErr {
        source: Box::new(std::io::Error::other("scripted network failure")),
        is_terminal: false,
        is_network_conn_err: true,
        trace: miru_daemon::trace!(),
    }))
}

#[tokio::test]
async fn network_failures_do_not_consume_attempt_budget() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    for step in [
        MockStep::Err,
        MockStep::NetworkErr,
        MockStep::Err,
        MockStep::NetworkErr,
        MockStep::Err,
    ] {
        mock.push_step(step);
    }
    mock.push_step(MockStep::Ok);
    let options = UploaderOptions {
        retry: RetryPolicy {
            attempts: 3,
            ..RetryPolicy::default()
        },
        ..UploaderOptions::default()
    };
    let (uploader, handle, _sleeps) = spawn_with_test_clock(mock.clone(), options);
    let job_a = make_job("a.log");
    let job_b = make_job("b.log");

    timed(uploader.enqueue(job_a.clone())).await.unwrap();
    for _ in 0..5 {
        timed(started_rx.recv()).await.unwrap();
    }

    timed(uploader.enqueue(job_b.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();

    timed(uploader.shutdown()).await.unwrap();
    timed(handle).await.unwrap();
    let mut expected = vec![job_a; 5];
    expected.push(job_b);
    assert_eq!(mock.recorded_calls(), expected);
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
    let (uploader, handle, _sleeps) = spawn_with_test_clock(mock.clone(), options);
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
    timed(handle).await.unwrap();
    let expected = vec![job_a.clone(), job_a.clone(), job_a, job_b];
    assert_eq!(mock.recorded_calls(), expected);
}

#[tokio::test]
async fn network_failure_past_max_job_age_drops_job() {
    let (mock, mut started_rx) = MockUploadExecutor::new();
    mock.push_step(MockStep::NetworkErr);
    mock.push_step(MockStep::Ok);
    let (uploader, handle, _sleeps) =
        spawn_with_test_clock(mock.clone(), UploaderOptions::default());
    let mut job_a = make_job("a.log");
    job_a.first_observed_at = Utc::now() - TimeDelta::days(8);
    let job_b = make_job("b.log");

    timed(uploader.enqueue(job_a.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();

    timed(uploader.enqueue(job_b.clone())).await.unwrap();
    timed(started_rx.recv()).await.unwrap();
    assert_eq!(timed(uploader.len()).await.unwrap(), 0);

    timed(uploader.shutdown()).await.unwrap();
    timed(handle).await.unwrap();
    assert_eq!(mock.recorded_calls(), vec![job_a, job_b]);
}
