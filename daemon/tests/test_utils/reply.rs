// external crates
use axum::body;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub bytes: Vec<u8>,
}

impl Reply {
    pub async fn read(response: Response) -> Self {
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = body::to_bytes(response.into_body(), 65536).await.unwrap();
        Self {
            status,
            headers,
            bytes: bytes.to_vec(),
        }
    }
}
