// standard crates
use std::cell::Cell;

// internal crates
use crate::windows::scm::{exit_code, run_lifecycle, status, tests::*};

#[test]
fn reports_the_full_state_sequence_around_the_body() {
    let sink = RecordingSink::default();
    let ran = Cell::new(false);

    let result = run_lifecycle(&sink, || {
        ran.set(true);
        RunOutcome::Completed
    });

    assert!(result.is_ok());
    assert!(ran.get());
    assert_eq!(
        sink.states(),
        vec![
            ServiceState::StartPending,
            ServiceState::Running,
            ServiceState::StopPending,
            ServiceState::Stopped,
        ],
    );
}

#[test]
fn stopped_carries_the_exit_code_for_each_outcome() {
    for outcome in [RunOutcome::Completed, RunOutcome::Failed] {
        let sink = RecordingSink::default();

        let result = run_lifecycle(&sink, || outcome);

        assert!(result.is_ok(), "{outcome:?}");
        let last = sink.reported().pop().expect("Stopped is reported");
        assert_eq!(
            last,
            status(ServiceState::Stopped, exit_code(outcome)),
            "{outcome:?}",
        );
    }
}

#[test]
fn start_pending_failure_skips_the_body() {
    let sink = RecordingSink::failing_on(ServiceState::StartPending);
    let ran = Cell::new(false);

    let result = run_lifecycle(&sink, || {
        ran.set(true);
        RunOutcome::Completed
    });

    assert!(matches!(result, Err(ScmErr::NotLaunchedByScm { .. })));
    assert!(!ran.get());
    assert!(sink.reported().is_empty());
}

#[test]
fn running_failure_skips_the_body() {
    let sink = RecordingSink::failing_on(ServiceState::Running);
    let ran = Cell::new(false);

    let result = run_lifecycle(&sink, || {
        ran.set(true);
        RunOutcome::Completed
    });

    assert!(result.is_err());
    assert!(!ran.get());
    assert_eq!(sink.states(), vec![ServiceState::StartPending]);
}

#[test]
fn stop_pending_failure_still_reports_stopped() {
    let sink = RecordingSink::failing_on(ServiceState::StopPending);

    let result = run_lifecycle(&sink, || RunOutcome::Failed);

    assert!(matches!(result, Err(ScmErr::NotLaunchedByScm { .. })));
    assert_eq!(
        sink.states(),
        vec![
            ServiceState::StartPending,
            ServiceState::Running,
            ServiceState::Stopped,
        ],
    );
}
