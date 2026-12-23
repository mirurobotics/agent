// internal crates
use crate::errors::harnesses::{assert_error, Expected};
use backend_api::models::{Error as ApiError, ErrorResponse};
use miru_daemon::errors::{Code, Error};
use miru_daemon::http::errors::{
    reqwest_err_to_http_client_err, MockErr, RequestFailed, ReqwestErr, ReqwestErrKind, TimeoutErr,
};
use miru_daemon::http::request::{Meta, Params};
use miru_daemon::http::HTTPErr;

fn meta() -> Meta {
    Params::get("http://test/errors").meta().unwrap()
}

fn trace() -> Box<miru_daemon::errors::Trace> {
    miru_daemon::trace!()
}

#[path = "errors_request_failed.rs"]
pub mod request_failed;

pub mod timeout_err {
    use super::*;

    #[test]
    fn display_format() {
        let err = TimeoutErr {
            msg: "timed out".to_string(),
            request: meta(),
            trace: trace(),
        };
        let display = format!("{err}");
        assert!(display.contains("timed out"));
        assert!(display.contains("10 seconds"));
    }

    #[test]
    fn is_network_conn_err_returns_true() {
        let err = TimeoutErr {
            msg: "timed out".to_string(),
            request: meta(),
            trace: trace(),
        };
        assert_error(
            &err,
            Expected::new(
                Code::InternalServerError,
                reqwest::StatusCode::INTERNAL_SERVER_ERROR,
            )
            .with_network_conn_err(true),
        );
    }
}

pub mod reqwest_err_kind {
    use super::*;

    // We can't easily construct a real reqwest::Error, so we test display via
    // the HTTPErr wrapper and test is_network_conn_err on ReqwestErrKind.
    #[test]
    fn connection_is_network_conn_err() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let err = runtime
            .block_on(async {
                reqwest::Client::new()
                    .get("http://127.0.0.1:1")
                    .send()
                    .await
            })
            .unwrap_err();

        let reqwest_err = ReqwestErr {
            kind: ReqwestErrKind::Connection,
            request: meta(),
            source: err,
            trace: trace(),
        };
        let display = format!("{reqwest_err}");
        assert!(display.contains("network connection error"));
        assert_error(
            &reqwest_err,
            Expected::new(
                Code::InternalServerError,
                reqwest::StatusCode::INTERNAL_SERVER_ERROR,
            )
            .with_network_conn_err(true),
        );
    }

    #[test]
    fn other_is_not_network_connection_error() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let err = runtime
            .block_on(async {
                reqwest::Client::new()
                    .get("http://127.0.0.1:1")
                    .send()
                    .await
            })
            .unwrap_err();

        let reqwest_err = ReqwestErr {
            kind: ReqwestErrKind::Other,
            request: meta(),
            source: err,
            trace: trace(),
        };
        assert_error(
            &reqwest_err,
            Expected::new(
                Code::InternalServerError,
                reqwest::StatusCode::INTERNAL_SERVER_ERROR,
            ),
        );
    }

    #[tokio::test]
    async fn decode_body_display() {
        let err = reqwest::Client::new()
            .get("http://127.0.0.1:1")
            .send()
            .await
            .unwrap_err();

        let reqwest_err = ReqwestErr {
            kind: ReqwestErrKind::DecodeBody,
            request: meta(),
            source: err,
            trace: trace(),
        };
        let display = format!("{reqwest_err}");
        assert!(display.contains("decode response body"));
    }

    #[tokio::test]
    async fn other_display() {
        let err = reqwest::Client::new()
            .get("http://127.0.0.1:1")
            .send()
            .await
            .unwrap_err();

        let reqwest_err = ReqwestErr {
            kind: ReqwestErrKind::Other,
            request: meta(),
            source: err,
            trace: trace(),
        };
        let display = format!("{reqwest_err}");
        assert!(display.contains("reqwest crate error"));
    }
}

pub mod mock_err {
    use super::*;

    #[test]
    fn is_network_conn_err_delegates_to_field_true() {
        let err = MockErr {
            is_network_conn_err: true,
        };
        assert_error(
            &err,
            Expected::new(
                Code::InternalServerError,
                reqwest::StatusCode::INTERNAL_SERVER_ERROR,
            )
            .with_network_conn_err(true),
        );
    }

    #[test]
    fn is_network_conn_err_delegates_to_field_false() {
        let err = MockErr {
            is_network_conn_err: false,
        };
        assert_error(
            &err,
            Expected::new(
                Code::InternalServerError,
                reqwest::StatusCode::INTERNAL_SERVER_ERROR,
            ),
        );
    }

    #[test]
    fn display_format() {
        let err = MockErr {
            is_network_conn_err: true,
        };
        let display = format!("{err}");
        assert!(display.contains("true"));
    }

    #[test]
    fn non_status_error_is_not_terminal_through_dispatch() {
        let err = HTTPErr::MockErr(MockErr {
            is_network_conn_err: false,
        });
        assert!(!err.is_terminal());
    }
}

#[path = "errors_reqwest_err_to_http_client_err_fn.rs"]
pub mod reqwest_err_to_http_client_err_fn;
