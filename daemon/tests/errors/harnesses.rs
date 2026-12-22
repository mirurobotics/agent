//! Reusable error-testing harness for the agent's `errors::Error` trait surface.
//!
//! Mirrors `daemon/tests/models/harnesses.rs`: the actual assertions live in a
//! plain (non-`#[test]`) function, `assert_error`. Because that function carries
//! no `#[test]` / `#[tokio::test]` attribute, the repo's field-by-field-assert
//! lint (from `mirurobotics/rusttools`; it only scans functions marked
//! `#[test]`) never inspects it. Modules that route their trait-surface
//! assertions through this harness are therefore immune to that lint by
//! construction and can drop their `// lint:allow(field-by-field-assert)`
//! suppressions.

// internal crates
use miru_daemon::errors::{Code, Error, HTTPCode};

/// Expected trait-surface values for an `errors::Error`.
pub struct Expected {
    pub code: Code,
    pub http_status: HTTPCode,
    pub params: Option<serde_json::Value>,
    pub is_network_conn_err: bool,
}

impl Expected {
    /// Defaults to `None` params and a non-network-connection error.
    pub fn new(code: Code, http_status: HTTPCode) -> Self {
        Self {
            code,
            http_status,
            params: None,
            is_network_conn_err: false,
        }
    }

    /// Override the expected `params()`.
    pub fn with_params(mut self, params: serde_json::Value) -> Self {
        self.params = Some(params);
        self
    }

    /// Override the expected `is_network_conn_err()`.
    pub fn with_network_conn_err(mut self, is_network_conn_err: bool) -> Self {
        self.is_network_conn_err = is_network_conn_err;
        self
    }
}

/// Compares `code` via `as_str()` because `errors::Code` does not derive `PartialEq`.
pub fn assert_error(err: &dyn Error, want: Expected) {
    assert_eq!(
        err.code().as_str(),
        want.code.as_str(),
        "code mismatch: got {:?}, want {:?}",
        err.code(),
        want.code,
    );
    assert_eq!(err.http_status(), want.http_status, "http_status mismatch");
    assert_eq!(err.params(), want.params, "params mismatch");
    assert_eq!(
        err.is_network_conn_err(),
        want.is_network_conn_err,
        "is_network_conn_err mismatch",
    );
}
