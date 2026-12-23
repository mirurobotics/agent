// internal crates
use crate::data_uploads::upload::transfer::tests::*;

// external crates
use aws_smithy_runtime_api::client::http::{
    HttpClient, HttpConnector, HttpConnectorFuture, HttpConnectorSettings, SharedHttpConnector,
};
use aws_smithy_runtime_api::client::orchestrator::HttpRequest;
use aws_smithy_runtime_api::client::result::ConnectorError;
use aws_smithy_runtime_api::client::runtime_components::RuntimeComponents;
use http_body_util::BodyExt;

const GCS_PUT_URI: &str = "https://storage.googleapis.com/my-bucket/logs/a.log?x-id=PutObject";

#[tokio::test]
async fn gcs_scheme_without_credentials_errs() {
    let creds = credentials("gcs", Value::Null, Value::Null);
    let err = SdkTransfer::default()
        .transfer(&creds, &upload_checkpoint(), &File::new("/data/a.log"))
        .await
        .unwrap_err();

    assert!(
        matches!(transfer_err(&err), TransferErr::MissingGcsCredentials),
        "got: {err:?}"
    );
}

#[tokio::test]
async fn gcs_invalid_token_surfaces_executor_err() {
    let creds = credentials("gcs", Value::Null, gcs_credentials_json("bad\ntoken"));
    let err = SdkTransfer::default()
        .transfer(&creds, &upload_checkpoint(), &File::new("/data/a.log"))
        .await
        .unwrap_err();

    assert!(matches!(err, UploadErr::ExecutorErr(_)), "got: {err:?}");
    assert!(!err.is_network_conn_err());
    assert!(!err.is_terminal());
}

#[tokio::test]
async fn gcs_transfer_puts_object_to_bucket_name_and_key() {
    let replay = StaticReplayClient::new(vec![ReplayEvent::new(
        s3_req("PUT", GCS_PUT_URI),
        s3_resp(200, &[]),
    )]);
    let src = temp_file_with(b"hello world").await;
    let creds = credentials("gcs", Value::Null, gcs_credentials_json("vended-token"));

    SdkTransfer::with_http_client(replay.clone())
        .transfer(&creds, &upload_checkpoint(), src.file())
        .await
        .unwrap();

    let requests = replay.actual_requests().collect::<Vec<_>>();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].uri().to_string(), GCS_PUT_URI);
    let headers = requests[0].headers();
    assert_eq!(headers.get("authorization"), Some("Bearer vended-token"));
    assert_eq!(headers.get("x-goog-meta-device_id"), Some("dvc_1"));
    let body = requests[0].body().try_clone().unwrap();
    let sent = body.collect().await.unwrap().to_bytes();
    assert_eq!(
        sent,
        &b"hello world"[..],
        "GCS should get the body without aws-chunked framing"
    );
}

#[tokio::test]
async fn gcs_put_failure_maps_to_executor_err() {
    let replay = StaticReplayClient::new(vec![ReplayEvent::new(
        s3_req("PUT", GCS_PUT_URI),
        s3_access_denied_resp(),
    )]);
    let src = temp_file_with(b"hello world").await;
    let creds = credentials("gcs", Value::Null, gcs_credentials_json("vended-token"));

    let err = SdkTransfer::with_http_client(replay)
        .transfer(&creds, &upload_checkpoint(), src.file())
        .await
        .unwrap_err();

    assert!(matches!(err, UploadErr::ExecutorErr(_)), "got: {err:?}");
    assert!(!err.is_network_conn_err());
    assert!(!err.is_terminal());
}

#[tokio::test]
async fn gcs_default_store_fails_offline_on_missing_file() {
    let creds = credentials("gcs", Value::Null, gcs_credentials_json("valid-token"));
    let missing = missing_file();

    let err = SdkTransfer::default()
        .transfer(&creds, &upload_checkpoint(), &missing)
        .await
        .unwrap_err();

    assert!(matches!(err, UploadErr::ExecutorErr(_)), "got: {err:?}");
}

#[derive(Clone, Debug)]
struct Refused;

impl HttpConnector for Refused {
    fn call(&self, _: HttpRequest) -> HttpConnectorFuture {
        let refused = std::io::Error::from(std::io::ErrorKind::ConnectionRefused);
        HttpConnectorFuture::ready(Err(ConnectorError::io(refused.into())))
    }
}

impl HttpClient for Refused {
    fn http_connector(
        &self,
        _: &HttpConnectorSettings,
        _: &RuntimeComponents,
    ) -> SharedHttpConnector {
        SharedHttpConnector::new(self.clone())
    }
}

#[tokio::test]
async fn gcs_connection_failure_is_classified_network() {
    let src = temp_file_with(b"hello world").await;
    let creds = credentials("gcs", Value::Null, gcs_credentials_json("vended-token"));

    let err = SdkTransfer::with_http_client(Refused)
        .transfer(&creds, &upload_checkpoint(), src.file())
        .await
        .unwrap_err();

    assert!(matches!(err, UploadErr::ExecutorErr(_)), "got: {err:?}");
    assert!(err.is_network_conn_err(), "got: {err:?}");
    assert!(!err.is_terminal());
}
