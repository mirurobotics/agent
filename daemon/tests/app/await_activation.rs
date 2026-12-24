// standard crates
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration as StdDuration;

// internal crates
use crate::test_utils::{filesys::files as test_files, layout::TempLayout};
use miru_daemon::app::await_activation::{await_activation, Outcome};
use miru_daemon::disk::Layout;

// ============================ TESTS ============================ //
#[tokio::test]
async fn activates_immediately_when_keys_already_present() {
    let TempLayout { layout, _tmp } = TempLayout::with_auth_dir("wait_activates_immediately").await;
    write_keys(&layout).await;

    let sleep_count = Arc::new(AtomicUsize::new(0));
    let counter = sleep_count.clone();
    let sleep_fn = move |_: StdDuration| {
        let counter = counter.clone();
        async move {
            counter.fetch_add(1, Ordering::SeqCst);
        }
    };

    let shutdown = std::future::pending::<()>();

    let outcome = await_activation(&layout, sleep_fn, shutdown).await;

    assert_eq!(outcome, Outcome::Activated);
    assert_eq!(
        sleep_count.load(Ordering::SeqCst),
        0,
        "should not sleep even once when activation is already complete",
    );
}

#[tokio::test]
async fn activates_after_n_cycles() {
    let TempLayout { layout, _tmp } = TempLayout::with_auth_dir("wait_activates_after_n").await;

    let activate_after: usize = 3;
    let sleep_count = Arc::new(AtomicUsize::new(0));
    let counter = sleep_count.clone();
    let layout_for_sleep = layout.clone();

    let sleep_fn = move |_: StdDuration| {
        let call_index = counter.fetch_add(1, Ordering::SeqCst);
        let layout = layout_for_sleep.clone();
        async move {
            if call_index + 1 == activate_after {
                let auth = layout.auth();
                test_files::seed(&auth.private_key(), "private").await;
                test_files::seed(&auth.public_key(), "public").await;
            }
        }
    };

    let shutdown = std::future::pending::<()>();
    let outcome = await_activation(&layout, sleep_fn, shutdown).await;

    assert_eq!(outcome, Outcome::Activated);
    assert_eq!(
        sleep_count.load(Ordering::SeqCst),
        activate_after,
        "should sleep exactly N times: assert_activated misses N times, sleep injects keys on Nth, next check succeeds",
    );
}

#[tokio::test]
async fn shutdown_during_wait_returns_shutdown_requested() {
    let TempLayout { layout, _tmp } = TempLayout::with_auth_dir("wait_shutdown_during").await;

    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();

    let sleep_count = Arc::new(AtomicUsize::new(0));
    let counter = sleep_count.clone();
    let shutdown_tx = Arc::new(tokio::sync::Mutex::new(Some(shutdown_tx)));
    let tx_for_sleep = shutdown_tx.clone();

    let sleep_fn = move |_: StdDuration| {
        let call_index = counter.fetch_add(1, Ordering::SeqCst);
        let tx = tx_for_sleep.clone();
        async move {
            if call_index + 1 == 5 {
                if let Some(tx) = tx.lock().await.take() {
                    let _ = tx.send(());
                }
            }
        }
    };

    let shutdown = async move {
        let _ = shutdown_rx.await;
    };

    let outcome = await_activation(&layout, sleep_fn, shutdown).await;

    assert_eq!(outcome, Outcome::ShutdownRequested);
    assert_eq!(
        sleep_count.load(Ordering::SeqCst),
        6,
        "select! should call sleep_fn once more before it polls shutdown, then stop",
    );
}

#[tokio::test]
async fn shutdown_wins_when_already_signaled_at_entry() {
    let TempLayout { layout, _tmp } = TempLayout::with_auth_dir("wait_shutdown_immediate").await;

    let sleep_count = Arc::new(AtomicUsize::new(0));
    let counter = sleep_count.clone();
    let sleep_fn = move |_: StdDuration| {
        let counter = counter.clone();
        async move {
            counter.fetch_add(1, Ordering::SeqCst);
        }
    };

    let shutdown = std::future::ready(());

    let outcome = await_activation(&layout, sleep_fn, shutdown).await;

    assert_eq!(outcome, Outcome::ShutdownRequested);
    assert_eq!(
        sleep_count.load(Ordering::SeqCst),
        0,
        "a shutdown that is already signaled should win before the first sleep",
    );
}

async fn write_keys(layout: &Layout) {
    let auth = layout.auth();
    test_files::seed(&auth.private_key(), "private").await;
    test_files::seed(&auth.public_key(), "public").await;
}
