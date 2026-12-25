//! Windows Service Control Manager integration.
//!
//! [`scm`] holds the control handler and status lifecycle and compiles only
//! on Windows. [`crate::startup`] owns `ServiceMain`.
//! [`errors`] compiles everywhere so Linux can test `NotLaunchedByScm`.
//! Portable stop types live in [`crate::shutdown`].

pub mod errors;
#[cfg(windows)]
pub mod scm;
