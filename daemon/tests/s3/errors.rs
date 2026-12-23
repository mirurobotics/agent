// internal crates
use crate::test_utils::filesys::missing_file;
use miru_daemon::errors::{Code, Error};
use miru_daemon::filesys::{self, files};
use miru_daemon::s3::errors::{
    ConnectionErr, InvalidResponseErr, LocalIoErr, NoSuchUploadErr, ObjectNotFoundErr,
    RequestFailedErr,
};
use miru_daemon::s3::{Object, S3Err};

#[test]
fn object_not_found_maps_to_resource_not_found() {
    let err = S3Err::ObjectNotFoundErr(ObjectNotFoundErr {
        object: object(),
        trace: miru_daemon::trace!(),
    });
    assert!(matches!(err.code(), Code::ResourceNotFound));
    assert_eq!(err.http_status().as_u16(), 404);
    assert!(!err.is_network_conn_err());
    assert!(err.to_string().contains("object not found"));
}

#[test]
fn no_such_upload_maps_to_resource_not_found() {
    let err = S3Err::NoSuchUploadErr(NoSuchUploadErr {
        object: object(),
        upload_id: "u".to_string(),
        trace: miru_daemon::trace!(),
    });
    assert!(matches!(err.code(), Code::ResourceNotFound));
    assert_eq!(err.http_status().as_u16(), 404);
    assert!(!err.is_network_conn_err());
    assert!(err.to_string().contains("no such multipart upload"));
}

#[test]
fn connection_err_is_network_conn_err() {
    let err = S3Err::ConnectionErr(ConnectionErr {
        object: object(),
        msg: "boom".to_string(),
        trace: miru_daemon::trace!(),
    });
    assert!(err.is_network_conn_err());
    assert!(matches!(err.code(), Code::InternalServerError));
    assert!(err.to_string().contains("connection error"));
}

#[test]
fn request_failed_defaults_to_internal_server_error() {
    let err = S3Err::RequestFailedErr(RequestFailedErr {
        operation: "get_object".to_string(),
        object: object(),
        status: None,
        msg: "nope".to_string(),
        trace: miru_daemon::trace!(),
    });
    assert!(matches!(err.code(), Code::InternalServerError));
    assert_eq!(err.http_status().as_u16(), 500);
    assert!(!err.is_network_conn_err());
    let msg = err.to_string();
    assert!(msg.contains("unknown"));
}

#[test]
fn invalid_response_defaults_to_internal_server_error() {
    let err = S3Err::InvalidResponseErr(InvalidResponseErr {
        operation: "get_object".to_string(),
        object: object(),
        msg: "bad body".to_string(),
        trace: miru_daemon::trace!(),
    });
    assert!(matches!(err.code(), Code::InternalServerError));
    assert_eq!(err.http_status().as_u16(), 500);
    assert!(err.to_string().contains("invalid response"));
}

#[test]
fn local_io_err_defaults_to_internal_server_error() {
    let err = S3Err::LocalIoErr(LocalIoErr {
        operation: "get_object".to_string(),
        object: object(),
        msg: "no such file or directory".to_string(),
        trace: miru_daemon::trace!(),
    });
    assert!(matches!(err.code(), Code::InternalServerError));
    assert_eq!(err.http_status().as_u16(), 500);
    assert!(!err.is_network_conn_err());
    let msg = err.to_string();
    assert!(msg.contains("s3://bucket/key"));
    assert!(msg.contains("no such file or directory"));
}

#[test]
fn request_failed_display_includes_object_and_status() {
    let err = S3Err::RequestFailedErr(RequestFailedErr {
        operation: "put_object".to_string(),
        object: object(),
        status: Some(403),
        msg: "denied".to_string(),
        trace: miru_daemon::trace!(),
    });
    let msg = err.to_string();
    assert!(msg.contains("s3://bucket/key"));
    assert!(msg.contains("403"));
}

// A `FileSysErr` produced by a real (failing) filesystem op converts
// into an `S3Err` via `From<filesys::FileSysErr>`, and the resulting
// variant delegates its trait behavior (code / http_status / Display)
// to the underlying error.
#[tokio::test]
async fn filesys_err_delegates_to_underlying_error() {
    let fs_err: filesys::FileSysErr = files::read_bytes(&missing_file()).await.unwrap_err();
    let want_code = format!("{:?}", fs_err.code());
    let want_status = fs_err.http_status().as_u16();
    let want_display = fs_err.to_string();

    let err: S3Err = fs_err.into();

    assert!(matches!(err, S3Err::FileSysErr(_)));
    assert_eq!(format!("{:?}", err.code()), want_code);
    assert_eq!(err.http_status().as_u16(), want_status);
    assert!(!err.is_network_conn_err());
    assert_eq!(err.to_string(), want_display);
}

fn object() -> Object {
    Object {
        bucket: "bucket".to_string(),
        key: "key".to_string(),
    }
}

#[path = "errors_sdk_mapping.rs"]
mod sdk_mapping;
