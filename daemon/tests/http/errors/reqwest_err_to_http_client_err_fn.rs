// internal crates
use super::*;

// external crates
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[tokio::test]
async fn connection_error_maps_to_connection() {
    let err = reqwest::Client::new()
        .get("http://127.0.0.1:1")
        .send()
        .await
        .unwrap_err();
    assert!(err.is_connect());

    let result = reqwest_err_to_http_client_err(err, meta(), trace());
    match result {
        HTTPErr::ReqwestErr(err) => assert_eq!(err.kind, ReqwestErrKind::Connection),
        other => panic!("expected ReqwestErr(Connection), got: {other}"),
    }
}

#[tokio::test]
async fn timeout_error_maps_to_timeout() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (_socket, _) = listener.accept().await.unwrap();
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
    });

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(50))
        .build()
        .unwrap();
    let err = client
        .get(format!("http://{addr}/"))
        .send()
        .await
        .unwrap_err();
    assert!(err.is_timeout());

    let result = reqwest_err_to_http_client_err(err, meta(), trace());
    match result {
        HTTPErr::TimeoutErr(err) => assert!(!err.msg.is_empty()),
        other => panic!("expected TimeoutErr, got: {other}"),
    }
}

#[tokio::test]
async fn decode_error_maps_to_decode_body() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(respond_once(
        listener,
        b"HTTP/1.1 200 OK\r\ncontent-length: 11\r\n\r\nnot json!!!",
    ));

    let resp = reqwest::get(format!("http://{addr}/")).await.unwrap();
    let err = resp.json::<serde_json::Value>().await.unwrap_err();
    assert!(err.is_decode());

    let result = reqwest_err_to_http_client_err(err, meta(), trace());
    match result {
        HTTPErr::ReqwestErr(err) => assert_eq!(err.kind, ReqwestErrKind::DecodeBody),
        other => panic!("expected ReqwestErr(DecodeBody), got: {other}"),
    }
}

#[tokio::test]
async fn status_error_maps_to_other() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(respond_once(
        listener,
        b"HTTP/1.1 400 Bad Request\r\ncontent-length: 0\r\n\r\n",
    ));

    let resp = reqwest::get(format!("http://{addr}/")).await.unwrap();
    let err = resp.error_for_status().unwrap_err();
    assert!(!err.is_connect() && !err.is_timeout() && !err.is_decode());

    let result = reqwest_err_to_http_client_err(err, meta(), trace());
    match result {
        HTTPErr::ReqwestErr(err) => assert_eq!(err.kind, ReqwestErrKind::Other),
        other => panic!("expected ReqwestErr(Other), got: {other}"),
    }
}

async fn respond_once(listener: tokio::net::TcpListener, response: &'static [u8]) {
    let (mut socket, _) = listener.accept().await.unwrap();
    {
        let mut reader = BufReader::new(&mut socket);
        let mut line = String::new();
        loop {
            line.clear();
            if reader.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" {
                break;
            }
        }
    }
    socket.write_all(response).await.unwrap();
    socket.shutdown().await.unwrap();
}
