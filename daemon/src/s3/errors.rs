// internal crates
use crate::errors::{Code, HTTPCode, Trace};
use crate::filesys::{self, file::File};
use crate::s3::Object;

// external crates
use aws_sdk_s3::config::http::HttpResponse;
use aws_sdk_s3::error::{ProvideErrorMetadata, SdkError};
use aws_sdk_s3::primitives::ByteStreamError;

#[derive(Debug, thiserror::Error)]
#[error("object not found: {object}")]
pub struct ObjectNotFoundErr {
    pub object: Object,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for ObjectNotFoundErr {
    fn code(&self) -> Code {
        Code::ResourceNotFound
    }

    fn http_status(&self) -> HTTPCode {
        HTTPCode::NOT_FOUND
    }
}

#[derive(Debug, thiserror::Error)]
#[error("no such multipart upload '{upload_id}' for object '{object}'")]
pub struct NoSuchUploadErr {
    pub object: Object,
    pub upload_id: String,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for NoSuchUploadErr {
    fn code(&self) -> Code {
        Code::ResourceNotFound
    }

    fn http_status(&self) -> HTTPCode {
        HTTPCode::NOT_FOUND
    }
}

#[derive(Debug, thiserror::Error)]
#[error("connection error for object '{object}': {msg}")]
pub struct ConnectionErr {
    pub object: Object,
    pub msg: String,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for ConnectionErr {
    fn is_network_conn_err(&self) -> bool {
        true
    }
}

#[derive(Debug, thiserror::Error)]
pub struct RequestFailedErr {
    pub operation: String,
    pub object: Object,
    pub status: Option<u16>,
    pub msg: String,
    pub trace: Box<Trace>,
}

impl std::fmt::Display for RequestFailedErr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let status = self
            .status
            .map(|code| code.to_string())
            .unwrap_or_else(|| "unknown".to_string());
        write!(
            f,
            "S3 {} request for object '{}' failed with status {}: {}",
            self.operation, self.object, status, self.msg
        )
    }
}

impl crate::errors::Error for RequestFailedErr {}

#[derive(Debug, thiserror::Error)]
#[error("invalid response from S3 {operation} request for object '{object}': {msg}")]
pub struct InvalidResponseErr {
    pub operation: String,
    pub object: Object,
    pub msg: String,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for InvalidResponseErr {}

#[derive(Debug, thiserror::Error)]
#[error("local I/O error during {operation} for object '{object}': {msg}")]
pub struct LocalIoErr {
    pub operation: String,
    pub object: Object,
    pub msg: String,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for LocalIoErr {}

#[derive(Debug, thiserror::Error)]
pub enum S3Err {
    #[error(transparent)]
    ObjectNotFoundErr(ObjectNotFoundErr),
    #[error(transparent)]
    NoSuchUploadErr(NoSuchUploadErr),
    #[error(transparent)]
    ConnectionErr(ConnectionErr),
    #[error(transparent)]
    RequestFailedErr(RequestFailedErr),
    #[error(transparent)]
    InvalidResponseErr(InvalidResponseErr),
    #[error(transparent)]
    LocalIoErr(LocalIoErr),
    #[error(transparent)]
    FileSysErr(filesys::FileSysErr),
}

impl From<filesys::FileSysErr> for S3Err {
    fn from(err: filesys::FileSysErr) -> Self {
        Self::FileSysErr(err)
    }
}

crate::impl_error!(S3Err {
    ObjectNotFoundErr,
    NoSuchUploadErr,
    ConnectionErr,
    RequestFailedErr,
    InvalidResponseErr,
    LocalIoErr,
    FileSysErr,
});

/// Checks the raw response status, so it works for any operation's error enum `E`.
pub fn is_not_found<E>(err: &SdkError<E>) -> bool {
    status(err) == Some(HTTPCode::NOT_FOUND)
}

pub fn is_precondition_failed<E: ProvideErrorMetadata>(err: &SdkError<E>) -> bool {
    status(err) == Some(HTTPCode::PRECONDITION_FAILED) || err.code() == Some("PreconditionFailed")
}

fn status<E>(err: &SdkError<E>) -> Option<HTTPCode> {
    let code = err.raw_response()?.status().as_u16();
    HTTPCode::from_u16(code).ok()
}

/// Callers handle [`is_not_found`] first, since some treat a 404 as a success.
// lint:allow(funclen) — error mapping table; one arm per SdkError case
pub fn map_sdk_err<E>(operation: &str, object: &Object, err: SdkError<E>) -> S3Err
where
    E: std::error::Error + 'static,
{
    match err {
        SdkError::TimeoutError(err) => S3Err::ConnectionErr(ConnectionErr {
            object: object.clone(),
            msg: format!("request timed out: {err:?}"),
            trace: crate::trace!(),
        }),
        SdkError::DispatchFailure(err) if err.is_user() => S3Err::LocalIoErr(LocalIoErr {
            operation: operation.to_string(),
            object: object.clone(),
            msg: format!("request body failed: {err:?}"),
            trace: crate::trace!(),
        }),
        SdkError::DispatchFailure(err) => S3Err::ConnectionErr(ConnectionErr {
            object: object.clone(),
            msg: format!("failed to dispatch request: {err:?}"),
            trace: crate::trace!(),
        }),
        SdkError::ResponseError(err) => {
            let status = err.raw().status().as_u16();
            S3Err::RequestFailedErr(RequestFailedErr {
                operation: operation.to_string(),
                object: object.clone(),
                status: Some(status),
                msg: "response could not be parsed".to_string(),
                trace: crate::trace!(),
            })
        }
        SdkError::ConstructionFailure(err) => S3Err::RequestFailedErr(RequestFailedErr {
            operation: operation.to_string(),
            object: object.clone(),
            status: None,
            msg: format!("failed to construct request: {err:?}"),
            trace: crate::trace!(),
        }),
        SdkError::ServiceError(err) => {
            let status = err.raw().status().as_u16();
            let explanation = error_explanation(err.raw());
            let source = err.into_err();
            let msg = match explanation {
                Some(text) => format!("{source}: {text}"),
                None => source.to_string(),
            };
            S3Err::RequestFailedErr(RequestFailedErr {
                operation: operation.to_string(),
                object: object.clone(),
                status: Some(status),
                msg,
                trace: crate::trace!(),
            })
        }
        other => S3Err::RequestFailedErr(RequestFailedErr {
            operation: operation.to_string(),
            object: object.clone(),
            status: None,
            msg: format!("request failed: {other}"),
            trace: crate::trace!(),
        }),
    }
}

// The rest of the body is left out, since S3 can echo signed headers in it.
fn error_explanation(resp: &HttpResponse) -> Option<String> {
    let body = std::str::from_utf8(resp.body().bytes()?).ok()?;
    // lint:allow(funccomment) — only `<Details>` names what GCS denied, and the SDK skips it
    let parts: Vec<&str> = ["Message", "Details"]
        .into_iter()
        .filter_map(|tag| xml_element(body, tag))
        .filter(|text| !text.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

fn xml_element<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let (_, rest) = xml.split_once(&format!("<{tag}>"))?;
    let (text, _) = rest.split_once(&format!("</{tag}>"))?;
    Some(text.trim())
}

/// Maps a local I/O error hit while streaming an object body.
pub fn map_body_io_err(operation: &str, obj: &Object, file: &File, err: std::io::Error) -> S3Err {
    S3Err::LocalIoErr(LocalIoErr {
        operation: operation.to_string(),
        object: obj.clone(),
        msg: format!("filesystem I/O error at path '{file}': {err}"),
        trace: crate::trace!(),
    })
}

/// Maps an error reading the body off the wire to a retryable [`S3Err::ConnectionErr`].
pub fn map_body_read_err(operation: &str, object: &Object, err: &ByteStreamError) -> S3Err {
    S3Err::ConnectionErr(ConnectionErr {
        object: object.clone(),
        msg: format!("failed to read object body during {operation}: {err}"),
        trace: crate::trace!(),
    })
}

/// Maps a missing/unparseable required field in an S3 response to InvalidResponseErr.
pub fn missing_response_field(operation: &str, object: &Object, field: &str) -> S3Err {
    S3Err::InvalidResponseErr(InvalidResponseErr {
        operation: operation.to_string(),
        object: object.clone(),
        msg: format!("response did not include {field}"),
        trace: crate::trace!(),
    })
}

#[cfg(test)]
#[path = "."]
mod tests {
    use super::*;
    use crate::errors::Error as _;
    use aws_sdk_s3::error::{ConnectorError, ErrorMetadata};
    use aws_smithy_types::body::SdkBody;

    // A stand-in service error `E` for the mapper's generic parameter. The
    // timeout/construction/dispatch branches never inspect it.
    #[derive(Debug, thiserror::Error)]
    #[error("dummy service error")]
    struct DummyErr;

    #[test]
    fn timeout_maps_to_connection_err() {
        let err: SdkError<DummyErr> =
            SdkError::timeout_error(Box::<dyn std::error::Error + Send + Sync>::from("slow"));
        let mapped = map_sdk_err("get_object", &object(), err);
        assert!(matches!(mapped, S3Err::ConnectionErr(_)));
        assert!(mapped.is_network_conn_err());
    }

    #[test]
    fn dispatch_failure_maps_to_connection_err() {
        let err: SdkError<DummyErr> =
            SdkError::dispatch_failure(ConnectorError::io(Box::<
                dyn std::error::Error + Send + Sync,
            >::from("socket hangup")));
        let mapped = map_sdk_err("get_object", &object(), err);
        assert!(matches!(mapped, S3Err::ConnectionErr(_)));
        assert!(mapped.is_network_conn_err());
    }

    #[test]
    fn body_dispatch_failure_maps_to_local_io_err() {
        let source: Box<dyn std::error::Error + Send + Sync> = "file ended".into();
        let err: SdkError<DummyErr> = SdkError::dispatch_failure(ConnectorError::user(source));
        let mapped = map_sdk_err("upload_part", &object(), err);
        assert!(matches!(mapped, S3Err::LocalIoErr(_)));
        assert!(!mapped.is_network_conn_err());
    }

    #[test]
    fn response_error_maps_to_request_failed_with_status() {
        let err: SdkError<DummyErr> = SdkError::response_error(
            Box::<dyn std::error::Error + Send + Sync>::from("unparseable"),
            raw_response(500),
        );
        let mapped = map_sdk_err("get_object", &object(), err);
        match mapped {
            S3Err::RequestFailedErr(err) => assert_eq!(err.status, Some(500)),
            other => panic!("expected RequestFailedErr, got {other:?}"),
        }
    }

    #[test]
    fn service_error_maps_to_request_failed_with_status() {
        let err: SdkError<DummyErr> = SdkError::service_error(DummyErr, raw_response(403));
        let mapped = map_sdk_err("head_object", &object(), err);
        match mapped {
            S3Err::RequestFailedErr(err) => assert_eq!(err.status, Some(403)),
            other => panic!("expected RequestFailedErr, got {other:?}"),
        }
    }

    #[test]
    fn service_error_keeps_message_and_details() {
        let msg = service_error_msg(
            "<Error><Code>AccessDenied</Code><Message>Access denied.</Message>\
             <Details>sa@p.iam.gserviceaccount.com lacks storage.objects.create</Details></Error>",
        );
        assert_eq!(
            msg,
            "dummy service error: Access denied. \
             sa@p.iam.gserviceaccount.com lacks storage.objects.create"
        );
    }

    #[test]
    fn service_error_leaves_out_the_rest_of_the_body() {
        let msg = service_error_msg(
            "<Error><Code>SignatureDoesNotMatch</Code><Message>Signature mismatch.</Message>\
             <CanonicalRequest>x-amz-security-token:secret-session-token</CanonicalRequest></Error>",
        );
        assert_eq!(msg, "dummy service error: Signature mismatch.");

        let msg = service_error_msg("<html><body>proxy login</body></html>");
        assert_eq!(msg, "dummy service error");
    }

    // note: the `other` non-exhaustive fallback arm is genuinely uncoverable in a
    // test: `SdkError` is `#[non_exhaustive]`, so a hypothetical future variant
    // cannot be instantiated from outside the smithy crate. There is no public
    // constructor for it, so the arm exists only to keep the match exhaustive
    // against future SDK versions.
    #[test]
    fn construction_failure_is_request_failed_no_status() {
        let err: SdkError<DummyErr> =
            SdkError::construction_failure(Box::<dyn std::error::Error + Send + Sync>::from("bad"));
        let mapped = map_sdk_err("put_object", &object(), err);
        match mapped {
            S3Err::RequestFailedErr(err) => assert!(err.status.is_none()),
            other => panic!("expected RequestFailedErr, got {other:?}"),
        }
    }

    #[test]
    fn is_not_found_detects_404_and_ignores_no_response() {
        let not_found: SdkError<DummyErr> = SdkError::response_error(
            Box::<dyn std::error::Error + Send + Sync>::from("nf"),
            raw_response(404),
        );
        assert!(is_not_found(&not_found));

        let timeout: SdkError<DummyErr> =
            SdkError::timeout_error(Box::<dyn std::error::Error + Send + Sync>::from("slow"));
        assert!(!is_not_found(&timeout));
    }

    #[test]
    fn is_precondition_failed_detects_412_without_code() {
        let unparseable: SdkError<ErrorMetadata> = SdkError::response_error(
            Box::<dyn std::error::Error + Send + Sync>::from("unparseable"),
            raw_response(412),
        );
        assert!(is_precondition_failed(&unparseable));

        let timeout: SdkError<ErrorMetadata> =
            SdkError::timeout_error(Box::<dyn std::error::Error + Send + Sync>::from("slow"));
        assert!(!is_precondition_failed(&timeout));
    }

    #[test]
    fn missing_response_field_maps_to_invalid_response() {
        let mapped = missing_response_field("create_multipart_upload", &object(), "an upload id");
        assert!(matches!(mapped, S3Err::InvalidResponseErr(_)));
        assert_eq!(mapped.http_status().as_u16(), 500);
        assert!(mapped.to_string().contains("an upload id"));
    }

    fn service_error_msg(body: &str) -> String {
        let err: SdkError<DummyErr> =
            SdkError::service_error(DummyErr, raw_response_with_body(403, body));
        match map_sdk_err("put_object", &object(), err) {
            S3Err::RequestFailedErr(err) => err.msg,
            other => panic!("expected RequestFailedErr, got {other:?}"),
        }
    }

    // Builds a raw smithy HTTP response carrying `status` with an empty body, as
    // the SDK attaches to `ResponseError`/`ServiceError` variants. Goes through
    // the `http` crate so we reuse the `TryFrom<http::Response>` conversion the
    // SDK itself uses.
    fn raw_response(status: u16) -> HttpResponse {
        raw_response_with_body(status, "")
    }

    fn raw_response_with_body(status: u16, body: &str) -> HttpResponse {
        let http = http::Response::builder()
            .status(status)
            .body(SdkBody::from(body.to_string()))
            .unwrap();
        HttpResponse::try_from(http).unwrap()
    }

    fn object() -> Object {
        Object {
            bucket: "bucket".to_string(),
            key: "key".to_string(),
        }
    }

    mod body_mappers {
        use super::*;

        #[test]
        fn map_body_io_err_maps_to_local_io_err() {
            let err = std::io::Error::other("no space left on device");
            let file = File::new("/data/out.bin");
            let file_path = file.to_string();
            let mapped = map_body_io_err("get_object", &object(), &file, err);
            assert!(matches!(mapped, S3Err::LocalIoErr(_)));
            assert!(!mapped.is_network_conn_err());
            assert_eq!(mapped.http_status().as_u16(), 500);
            let msg = mapped.to_string();
            assert!(msg.contains("s3://bucket/key"));
            assert!(msg.contains(&file_path));
            assert!(msg.contains("no space left on device"));
        }

        #[test]
        fn map_body_read_err_maps_to_connection_err() {
            let err = ByteStreamError::from(std::io::Error::other("connection reset"));
            let mapped = map_body_read_err("get_object", &object(), &err);
            assert!(matches!(mapped, S3Err::ConnectionErr(_)));
            assert!(mapped.is_network_conn_err());
            assert!(mapped.to_string().contains("connection error"));
        }
    }

    #[path = "errors_error_types_tests.rs"]
    mod error_types;
}
