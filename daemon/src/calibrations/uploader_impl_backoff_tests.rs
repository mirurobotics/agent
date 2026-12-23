// internal crates
use crate::calibrations::uploader_impl::tests::*;

#[tokio::test]
async fn a_deadline_past_the_longest_backoff_is_pulled_in() {
    let fixture = Fixture::new();
    let ids = preloaded(&fixture, &["a"]).await;
    let mut queue = Queue::from_snapshot(1000, fixture.snapshot_file().await, Persistence::Durable);
    let far = received_at() + TimeDelta::days(30);
    assert!(queue.retry(ids[0], 1, far).await);
    let mut uploader = fixture.uploader().await;

    assert_backoff(&mut uploader, 3600).await;
}

#[tokio::test]
async fn retryable_errors_back_off_within_bounds() {
    let fixture = Fixture::new();
    for _ in 0..11 {
        fixture.sender.push(Step::Server);
    }
    let mut uploader = fixture.uploader().await;
    uploader.enqueue_report(&report("a")).await.unwrap();

    for expected in [10, 20, 40, 80, 160, 320, 640, 1280, 2560, 3600, 3600] {
        run_next_attempt(&mut uploader).await;
        assert_backoff(&mut uploader, expected).await;
        fixture.advance_secs(expected);
    }
}

#[tokio::test]
async fn network_errors_wait_a_flat_base() {
    let fixture = Fixture::new();
    for _ in 0..3 {
        fixture.sender.push(Step::Network);
    }
    let mut uploader = fixture.uploader().await;
    uploader.enqueue_report(&report("a")).await.unwrap();

    for _ in 0..3 {
        run_next_attempt(&mut uploader).await;
        assert_backoff(&mut uploader, 10).await;
        fixture.advance_secs(10);
    }
}

#[tokio::test]
async fn network_errors_do_not_use_up_attempts() {
    let fixture = Fixture::new();
    for _ in 0..3 {
        fixture.sender.push(Step::Network);
    }
    let options = UploaderOptions {
        retry: RetryPolicy {
            attempts: 1,
            ..RetryPolicy::default()
        },
        ..UploaderOptions::default()
    };
    let mut uploader = fixture.uploader_with(options).await;
    uploader.enqueue_report(&report("a")).await.unwrap();

    for _ in 0..3 {
        run_next_attempt(&mut uploader).await;
        fixture.advance_secs(10);
    }
    run_next_attempt(&mut uploader).await;

    assert_eq!(fixture.sent(), strings(&["a"; 4]));
}

#[tokio::test]
async fn each_report_backs_off_on_its_own() {
    let fixture = Fixture::new();
    fixture.sender.push(Step::Server);
    fixture.sender.push(Step::Ok);
    fixture.sender.push(Step::Server);
    preloaded(&fixture, &["a", "b"]).await;
    let mut uploader = fixture.uploader().await;

    run_next_attempt(&mut uploader).await;
    run_next_attempt(&mut uploader).await;
    assert_backoff(&mut uploader, 10).await;
    fixture.advance_secs(10);
    run_next_attempt(&mut uploader).await;
    assert_backoff(&mut uploader, 20).await;
    fixture.advance_secs(20);
    run_next_attempt(&mut uploader).await;

    assert_eq!(fixture.sent(), strings(&["a", "b", "a", "a"]));
}

#[tokio::test]
async fn terminal_rejection_is_dropped_not_retried() {
    let fixture = Fixture::new();
    fixture.sender.push(Step::Terminal);
    let mut uploader = fixture.uploader().await;
    let id = uploader.enqueue_report(&report("a")).await.unwrap();

    run_next_attempt(&mut uploader).await;

    assert_empty(&mut uploader).await;
    assert!(!fixture.report_file(id).exists());
}

#[tokio::test]
async fn a_report_out_of_attempts_is_dropped() {
    let fixture = Fixture::new();
    for _ in 0..3 {
        fixture.sender.push(Step::Server);
    }
    let options = UploaderOptions {
        retry: RetryPolicy {
            attempts: 3,
            ..RetryPolicy::default()
        },
        ..UploaderOptions::default()
    };
    let mut uploader = fixture.uploader_with(options).await;
    uploader.enqueue_report(&report("a")).await.unwrap();

    for wait in [10, 20] {
        run_next_attempt(&mut uploader).await;
        fixture.advance_secs(wait);
    }
    run_next_attempt(&mut uploader).await;

    assert_eq!(fixture.sent(), strings(&["a"; 3]));
    assert_empty(&mut uploader).await;
}

#[tokio::test]
async fn a_report_offline_for_weeks_is_kept() {
    let fixture = Fixture::new();
    fixture.sender.push(Step::Network);
    fixture.advance(TimeDelta::days(89));
    let mut uploader = fixture.uploader().await;
    uploader.enqueue_report(&report("a")).await.unwrap();

    run_next_attempt(&mut uploader).await;

    assert_backoff(&mut uploader, 10).await;
}

#[tokio::test]
async fn a_report_unsent_past_the_age_backstop_is_dropped() {
    let fixture = Fixture::new();
    fixture.sender.push(Step::Network);
    fixture.advance(TimeDelta::days(90));
    let mut uploader = fixture.uploader().await;
    uploader.enqueue_report(&report("a")).await.unwrap();

    run_next_attempt(&mut uploader).await;

    assert_empty(&mut uploader).await;
}

#[tokio::test]
async fn a_failing_report_past_the_age_cap_is_dropped() {
    let fixture = Fixture::new();
    fixture.sender.push(Step::Server);
    fixture.advance(TimeDelta::days(90));
    let mut uploader = fixture.uploader().await;
    uploader.enqueue_report(&report("a")).await.unwrap();

    run_next_attempt(&mut uploader).await;

    assert_empty(&mut uploader).await;
}

#[tokio::test]
async fn an_invalidation_ages_from_when_it_was_made() {
    let fixture = Fixture::new();
    fixture.sender.push(Step::Network);
    fixture.advance(TimeDelta::days(100));
    let mut uploader = fixture.uploader().await;
    let invalidation = invalidation_at(received_at() + TimeDelta::days(99));
    uploader.enqueue_invalidation(invalidation).await.unwrap();

    run_next_attempt(&mut uploader).await;

    assert_backoff(&mut uploader, 10).await;
}

async fn assert_backoff(uploader: &mut TestUploader, secs: u64) {
    let wait = Duration::from_secs(secs);
    assert_eq!(uploader.next_attempt().await, NextAttempt::Backoff(wait));
}
