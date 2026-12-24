// internal crates
use backend_api::models::{Error as ApiError, ErrorResponse};

// external crates
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use axum::Router;
use tokio::net::TcpListener;
use tokio::time::Duration;

pub struct Server {
    pub base_url: String,
    _handle: tokio::task::JoinHandle<()>,
}

pub async fn run_server(router: Router) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let handle = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    Server {
        base_url,
        _handle: handle,
    }
}

pub async fn ok() -> &'static str {
    "ok"
}

pub async fn hello() -> &'static str {
    "hello"
}

pub async fn empty() -> &'static str {
    ""
}

pub async fn echo(body: String) -> String {
    body
}

pub async fn json_response() -> Json<serde_json::Value> {
    Json(serde_json::json!({"name": "alice", "age": 30}))
}

pub async fn not_found() -> StatusCode {
    StatusCode::NOT_FOUND
}

pub async fn unauthorized() -> Response {
    let body = ErrorResponse::new(ApiError::new(
        "invalid_jwt_auth".to_string(),
        std::collections::HashMap::new(),
        "invalid token".to_string(),
    ));
    (StatusCode::UNAUTHORIZED, Json(body)).into_response()
}

pub async fn internal_server_error() -> StatusCode {
    StatusCode::INTERNAL_SERVER_ERROR
}

pub async fn bad_json() -> &'static str {
    "not valid json{"
}

pub async fn slow() -> &'static str {
    tokio::time::sleep(Duration::from_secs(5)).await;
    "done"
}
