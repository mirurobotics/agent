//! Unit-test fixture subset mounted by `daemon/src/lib.rs` as `crate::test_utils`.
//!
//! Every file reached from here except `step_clock.rs` is also compiled inside
//! the integration crate (`daemon/tests/mod.rs`) under a different parent module.
//! Fixture sources must therefore name the library as `miru_daemon::` and reach
//! sibling fixtures only through `super::` within `test_utils/` — never
//! `crate::mocks::…` or `crate::sync::…`, which resolve differently in the two trees.

#[path = "../mocks/calibration_sender.rs"]
pub mod calibration_sender;
#[path = "calibrations.rs"]
pub mod calibrations;
#[path = "../errors/harnesses.rs"]
pub mod error_harnesses;
#[path = "filesys/mod.rs"]
pub mod filesys;
#[path = "../mocks/http_client.rs"]
pub mod http_client;
#[path = "../mocks/http_requests.rs"]
pub mod http_requests;
#[path = "layout.rs"]
pub mod layout;
#[path = "mqtt.rs"]
pub mod mqtt;
#[path = "retention.rs"]
pub mod retention;
#[path = "step_clock.rs"]
pub mod step_clock;
#[path = "sync.rs"]
pub mod sync;
#[path = "../sync/sync_fixtures.rs"]
pub mod sync_fixtures;
#[path = "../mocks/syncer.rs"]
pub mod syncer;
#[path = "../mocks/token_manager.rs"]
pub mod token_manager;
#[path = "upload.rs"]
pub mod upload;
