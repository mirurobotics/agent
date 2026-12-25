// internal crates
use crate::app::await_activation::should_log;

#[test]
fn cycle_zero_is_silent_caller_logs_first_miss() {
    assert!(!should_log(0));
}

#[test]
fn cycle_one_is_silent() {
    assert!(!should_log(1));
}

#[test]
fn powers_of_two_through_1024_log() {
    for cycle in [2u64, 4, 8, 16, 32, 64, 128, 256, 512, 1024] {
        assert!(should_log(cycle), "expected log at cycle {cycle}");
    }
}

#[test]
fn multiples_of_1024_above_cap_log() {
    for cycle in [2048u64, 3072, 4096, 5120, 102_400, 1_048_576] {
        assert!(should_log(cycle), "expected heartbeat at cycle {cycle}");
    }
}

#[test]
fn off_cycle_values_are_silent() {
    for cycle in [
        3u64, 5, 7, 9, 17, 31, 63, 127, 255, 511, 513, 1023, 1025, 2047, 3071,
    ] {
        assert!(!should_log(cycle), "expected silent at cycle {cycle}");
    }
}

#[test]
fn non_multiples_of_1024_above_cap_are_silent() {
    assert!(!should_log(2049));
    assert!(!should_log(4097));
}
