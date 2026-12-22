// external crates
use axum::http::StatusCode;
#[allow(unused_imports)]
use tracing::{error, info, trace, warn};

pub type HTTPCode = StatusCode;

#[derive(Debug, Clone)]
pub enum Code {
    InternalServerError,
    ResourceNotFound,
    CursorExpired,
    MalformedCursor,
    InvalidRequest,
    CalibrationBufferFull,
    CalibrationTooLarge,
    CalibrationStoreFull,
    BackendError(String),
}

impl Code {
    pub fn as_str(&self) -> &str {
        match self {
            Self::InternalServerError => "internal_server_error",
            Self::ResourceNotFound => "resource_not_found",
            Self::CursorExpired => "cursor_expired",
            Self::MalformedCursor => "malformed_cursor",
            Self::InvalidRequest => "invalid_request",
            Self::CalibrationBufferFull => "calibration_buffer_full",
            Self::CalibrationTooLarge => "calibration_too_large",
            Self::CalibrationStoreFull => "calibration_store_full",
            Self::BackendError(code) => code,
        }
    }
}

pub trait Error: std::error::Error {
    fn code(&self) -> Code {
        Code::InternalServerError
    }
    fn http_status(&self) -> HTTPCode {
        HTTPCode::INTERNAL_SERVER_ERROR
    }
    fn params(&self) -> Option<serde_json::Value> {
        None
    }
    fn is_network_conn_err(&self) -> bool {
        false
    }
    fn is_terminal(&self) -> bool {
        false
    }
}

pub(crate) fn record_shutdown<T, E>(first_err: &mut Option<T>, target: &str, result: Result<(), E>)
where
    E: std::fmt::Display + Into<T>,
{
    if let Err(e) = result {
        error!("failed to shutdown {target}: {e}");
        first_err.get_or_insert(e.into());
    }
}

#[derive(Debug)]
pub struct Trace {
    pub file: &'static str,
    pub line: u32,
    pub backtrace: std::backtrace::Backtrace,
}

#[macro_export]
macro_rules! trace {
    () => {
        Box::new($crate::errors::Trace {
            file: file!(),
            line: line!(),
            backtrace: std::backtrace::Backtrace::capture(),
        })
    };
}

#[macro_export]
macro_rules! impl_error {
    ($enum_name:ident { $($variant:ident),+ $(,)? }) => {
        impl $crate::errors::Error for $enum_name {
            fn code(&self) -> $crate::errors::Code {
                match self {
                    $(Self::$variant(e) => e.code(),)+
                }
            }
            fn http_status(&self) -> $crate::errors::HTTPCode {
                match self {
                    $(Self::$variant(e) => e.http_status(),)+
                }
            }
            fn is_network_conn_err(&self) -> bool {
                match self {
                    $(Self::$variant(e) => e.is_network_conn_err(),)+
                }
            }
            fn is_terminal(&self) -> bool {
                match self {
                    $(Self::$variant(e) => e.is_terminal(),)+
                }
            }
            fn params(&self) -> Option<serde_json::Value> {
                match self {
                    $(Self::$variant(e) => e.params(),)+
                }
            }
        }
    };
}

#[macro_export]
macro_rules! deserialize_error {
    ($struct_name:expr, $field_name:expr, $default:expr) => {{
        ::tracing::error!(
            "'{}' missing from struct '{}', setting to default: '{:?}'",
            $field_name,
            $struct_name,
            $default
        );
        $default
    }};
}

#[macro_export]
macro_rules! deserialize_warn {
    ($struct_name:expr, $field_name:expr, $default:expr) => {{
        ::tracing::warn!(
            "'{}' missing from struct '{}', setting to default: '{:?}'",
            $field_name,
            $struct_name,
            $default
        );
        $default
    }};
}
