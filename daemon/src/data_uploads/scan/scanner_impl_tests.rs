// standard crates
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

// internal crates
use crate::data_uploads::scan::{
    rule::RuleScanner,
    scanner_impl::{tests::fixtures::*, ScannerArgs, ScannerImpl},
    state::{RuleState, ScannerSnapshot, StableFile},
    state_fixtures::{config, deployment, mcap_glob, upload_rule},
};
use crate::filesys::{files, Dir, File, PathExt};
use crate::test_utils::{filesys::dirs as test_dirs, step_clock::StepClock};

#[path = "scanner_impl_rules_tests.rs"]
mod rules;

#[path = "scanner_impl_rollout_tests.rs"]
mod rollout;

#[path = "scanner_impl_fixtures_tests.rs"]
mod fixtures;

#[path = "scanner_impl_snapshot_tests.rs"]
mod snapshot;

#[path = "scanner_impl_sinks_tests.rs"]
mod sinks;

#[path = "scanner_impl_scan_tests.rs"]
mod scan;

#[path = "scanner_impl_prune_tests.rs"]
mod prune;
