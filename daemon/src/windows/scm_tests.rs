// standard crates
use std::cell::{Cell, RefCell};
use std::time::Duration;

// internal crates
use crate::shutdown::{Latch, RunOutcome};
use crate::windows::{errors::ScmErr, scm::StatusSink};

// external crates
use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::ServiceControlHandlerResult;

#[derive(Default)]
struct RecordingSink {
    reported: RefCell<Vec<ServiceStatus>>,
    fail_on: Option<ServiceState>,
}

impl RecordingSink {
    fn failing_on(state: ServiceState) -> Self {
        Self {
            reported: RefCell::default(),
            fail_on: Some(state),
        }
    }

    fn reported(self) -> Vec<ServiceStatus> {
        self.reported.into_inner()
    }

    fn states(&self) -> Vec<ServiceState> {
        self.reported
            .borrow()
            .iter()
            .map(|status| status.current_state)
            .collect()
    }
}

impl StatusSink for RecordingSink {
    fn report(&self, status: ServiceStatus) -> Result<(), ScmErr> {
        if self.fail_on == Some(status.current_state) {
            return Err(ScmErr::NotLaunchedByScm {
                trace: crate::trace!(),
            });
        }
        self.reported.borrow_mut().push(status);
        Ok(())
    }
}

fn stop_pending() -> ServiceStatus {
    super::status(ServiceState::StopPending, ServiceExitCode::NO_ERROR)
}

mod handle_control {
    use super::*;
    use crate::windows::scm::handle_control;

    #[test]
    fn stop_triggers_without_reporting() {
        let latch = Latch::new();

        let result = handle_control(ServiceControl::Stop, &latch);

        assert!(matches!(result, ServiceControlHandlerResult::NoError));
        assert!(latch.is_triggered());
    }

    #[test]
    fn shutdown_triggers_without_reporting() {
        let latch = Latch::new();

        let result = handle_control(ServiceControl::Shutdown, &latch);

        assert!(matches!(result, ServiceControlHandlerResult::NoError));
        assert!(latch.is_triggered());
    }

    #[test]
    fn interrogate_is_acknowledged_without_side_effects() {
        let latch = Latch::new();

        let result = handle_control(ServiceControl::Interrogate, &latch);

        assert!(matches!(result, ServiceControlHandlerResult::NoError));
        assert!(!latch.is_triggered());
    }

    #[test]
    fn pause_is_not_implemented() {
        let latch = Latch::new();

        let result = handle_control(ServiceControl::Pause, &latch);

        assert!(matches!(
            result,
            ServiceControlHandlerResult::NotImplemented
        ));
        assert!(!latch.is_triggered());
    }
}

mod run_lifecycle {
    use super::*;
    use crate::windows::scm::{exit_code, run_lifecycle, status};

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
}

mod status {
    use super::*;
    use crate::windows::scm::status;

    #[test]
    fn running_accepts_stop_and_shutdown_without_hint() {
        assert_eq!(
            status(ServiceState::Running, ServiceExitCode::NO_ERROR),
            expected(
                ServiceState::Running,
                ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
                ServiceExitCode::NO_ERROR,
                Duration::ZERO,
            ),
        );
    }

    #[test]
    fn start_pending_accepts_nothing_with_30s_hint() {
        assert_eq!(
            status(ServiceState::StartPending, ServiceExitCode::NO_ERROR),
            expected(
                ServiceState::StartPending,
                ServiceControlAccept::empty(),
                ServiceExitCode::NO_ERROR,
                Duration::from_secs(30),
            ),
        );
    }

    #[test]
    fn stop_pending_accepts_nothing_with_30s_hint() {
        assert_eq!(
            stop_pending(),
            expected(
                ServiceState::StopPending,
                ServiceControlAccept::empty(),
                ServiceExitCode::NO_ERROR,
                Duration::from_secs(30),
            ),
        );
    }

    #[test]
    fn stopped_carries_the_exit_code() {
        assert_eq!(
            status(ServiceState::Stopped, ServiceExitCode::ServiceSpecific(1)),
            expected(
                ServiceState::Stopped,
                ServiceControlAccept::empty(),
                ServiceExitCode::ServiceSpecific(1),
                Duration::ZERO,
            ),
        );
    }

    fn expected(
        state: ServiceState,
        controls_accepted: ServiceControlAccept,
        exit_code: ServiceExitCode,
        wait_hint: Duration,
    ) -> ServiceStatus {
        ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted,
            exit_code,
            checkpoint: 0,
            wait_hint,
            process_id: None,
        }
    }
}

mod exit_code {
    use super::*;
    use crate::windows::scm::exit_code;

    #[test]
    fn completed_is_no_error() {
        assert_eq!(exit_code(RunOutcome::Completed), ServiceExitCode::NO_ERROR);
    }

    #[test]
    fn failed_is_service_specific_one() {
        assert_eq!(
            exit_code(RunOutcome::Failed),
            ServiceExitCode::ServiceSpecific(1)
        );
    }
}
