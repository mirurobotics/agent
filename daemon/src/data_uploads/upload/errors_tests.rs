// internal crates
use crate::authn::errors::{AuthnErr, MockError};
use crate::data_uploads::upload::errors::*;
use crate::errors::{Error as _, HTTPCode};
use crate::http::{
    errors::{HTTPErr, RequestFailed},
    request::Params,
};
use crate::s3;
use crate::test_utils::http_client::{app_err, network_err};

#[test]
fn classified_network_source_sets_flag() {
    let err = classified_executor_err(network_err());
    assert!(err.is_network_conn_err());
    assert!(!err.is_terminal());
}

#[test]
fn classified_non_network_source_clears_flag() {
    let err = classified_executor_err(app_err());
    assert!(!err.is_network_conn_err());
}

#[test]
fn classified_s3_connection_err_is_network() {
    let err = classified_executor_err(s3::S3Err::ConnectionErr(s3::errors::ConnectionErr {
        object: s3::Object {
            bucket: "bucket".to_string(),
            key: "key".to_string(),
        },
        msg: "connection refused".to_string(),
        trace: crate::trace!(),
    }));
    assert!(err.is_network_conn_err());
}

#[test]
fn classified_authn_mock_network_err_is_network() {
    let err = classified_executor_err(AuthnErr::MockError(MockError {
        is_network_conn_err: true,
        trace: crate::trace!(),
    }));
    assert!(err.is_network_conn_err());
}

#[test]
fn executor_err_defaults_to_non_network() {
    let err = executor_err("some message");
    assert!(!err.is_network_conn_err());
    assert!(!err.is_terminal());
}

#[test]
fn classified_terminal_source_is_terminal() {
    let err = classified_executor_err(HTTPErr::RequestFailed(RequestFailed {
        request: Params::get("http://test/uploads").meta().unwrap(),
        status: HTTPCode::BAD_REQUEST,
        error: None,
        trace: crate::trace!(),
    }));
    assert!(err.is_terminal());
    assert!(!err.is_network_conn_err());
}
