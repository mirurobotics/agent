// internal crates
use crate::startup::*;

#[test]
fn run_to_exit_code_maps_each_outcome() {
    let cases = [
        (RunOutcome::Completed, EXIT_SUCCESS),
        (RunOutcome::Failed, EXIT_FAILURE),
    ];
    for (outcome, exit_code) in cases {
        assert_eq!(exit_code, run_to_exit_code(async move { outcome }));
    }
}
