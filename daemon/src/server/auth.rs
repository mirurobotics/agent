// standard crates
use std::sync::Arc;

// internal crates
use crate::crypt::base64;
use crate::server::errors::{GenerateTokenErr, ServerErr};
use crate::trace;

// external crates
use aws_lc_rs::constant_time::verify_slices_are_equal;
use axum::{
    extract::Request,
    http::{header, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use secrecy::{ExposeSecret, SecretString};
use tracing::warn;

const TOKEN_BYTES: usize = 32;

/// Bearer token that TCP clients of the local device API must present.
#[derive(Debug)]
pub struct BearerToken(SecretString);

impl BearerToken {
    /// Generate a token from 32 bytes of the system CSPRNG.
    pub fn generate() -> Result<BearerToken, ServerErr> {
        let mut bytes = [0u8; TOKEN_BYTES];
        aws_lc_rs::rand::fill(&mut bytes)
            .map_err(|_| ServerErr::GenerateTokenErr(GenerateTokenErr { trace: trace!() }))?;
        let encoded = base64::encode_bytes_url_safe_no_pad(&bytes);
        Ok(BearerToken(SecretString::from(encoded)))
    }

    /// The raw token string.
    pub fn expose(&self) -> &str {
        self.0.expose_secret()
    }

    /// The token still wrapped, for code that stores it without reading it.
    pub fn secret(&self) -> &SecretString {
        &self.0
    }
}

/// Rejects requests without the bearer token; logs never include the presented credential.
pub async fn check_bearer(token: Arc<BearerToken>, req: Request, next: Next) -> Response {
    if !authorized(&req, &token) {
        warn!("Rejected local device API request without a valid bearer token");
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
        )
            .into_response();
    }
    next.run(req).await
}

fn authorized(req: &Request, token: &BearerToken) -> bool {
    let Some(value) = req.headers().get(header::AUTHORIZATION) else {
        return false;
    };
    let Ok(value) = value.to_str() else {
        return false;
    };
    let Some((scheme, credentials)) = value.split_once(' ') else {
        return false;
    };
    scheme.eq_ignore_ascii_case("Bearer")
        && verify_slices_are_equal(credentials.as_bytes(), token.expose().as_bytes()).is_ok()
}

#[cfg(test)]
#[path = "auth_tests.rs"]
mod tests;
