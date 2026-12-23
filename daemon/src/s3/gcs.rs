//! Google Cloud Storage through its S3-compatible XML API.
//!
//! GCS uploads use the same [`Store`](crate::s3::Store) as S3, pointed at
//! `storage.googleapis.com` and authenticated with the backend's downscoped
//! OAuth2 bearer token instead of SigV4. What differs from S3 lives here:
//!
//! - [`GcsInterceptor`] sets `Authorization: Bearer <token>` on every attempt,
//!   renames `x-amz-meta-*` headers to `x-goog-meta-*` (GCS silently drops the
//!   AWS form under bearer auth), and makes object writes create-only.
//! - [`TooManyRequests`] retries every HTTP 429. GCS's 429 codes
//!   (`TooManyRequests`, `RateLimitExceeded`) are not in the SDK's throttling
//!   list, so without it they get a single attempt.
//! - [`config`] turns the SDK's default request checksums off. For a streamed
//!   body the default is `aws-chunked` with a trailing checksum, which GCS
//!   stores as object bytes while still answering 200. Integrity comes from the
//!   `Content-MD5` the store sets instead (GCS rejects a mismatch with 400
//!   `BadDigest`).
//!
//! These rely on how GCS treats aws-sdk-s3's requests, which Google doesn't
//! document. The unit tests pin the requests we send.

// internal crates
use crate::errors::HTTPCode;
use crate::s3::sdk;

// external crates
use aws_sdk_s3::config::interceptors::{BeforeTransmitInterceptorContextMut, InterceptorContext};
use aws_sdk_s3::config::retry::{ClassifyRetry, RetryAction};
use aws_sdk_s3::config::{
    ConfigBag, Intercept, Region, RequestChecksumCalculation, ResponseChecksumValidation,
    RuntimeComponents, SharedHttpClient,
};
use aws_sdk_s3::error::BoxError;
use aws_sdk_s3::primitives::ByteStream;
use aws_smithy_runtime_api::http::Headers;
use base64::Engine;
use md5::{Digest, Md5};
use secrecy::{ExposeSecret, SecretString};

const ENDPOINT: &str = "https://storage.googleapis.com";

const AMZ_META: &str = "x-amz-meta-";
const GOOG_META: &str = "x-goog-meta-";

/// The backend's OAuth2 access token for one upload.
#[derive(Debug)]
pub struct Token(SecretString);

impl Token {
    /// `None` unless `token` fits in a header; a later failure would look like a retryable error.
    pub fn new(token: impl Into<String>) -> Option<Self> {
        let token = token.into();
        let is_printable = token.bytes().all(|b| b.is_ascii_graphic() || b == b' ');
        (!token.is_empty() && is_printable).then(|| Self(SecretString::from(token)))
    }
}

/// The SDK config for a GCS [`Store`](crate::s3::Store).
pub fn config(token: Token, http_client: SharedHttpClient) -> aws_sdk_s3::Config {
    sdk::base_config(http_client)
        .endpoint_url(ENDPOINT)
        .region(Region::new("auto"))
        .force_path_style(true)
        .request_checksum_calculation(RequestChecksumCalculation::WhenRequired)
        .response_checksum_validation(ResponseChecksumValidation::WhenRequired)
        .allow_no_auth()
        .interceptor(GcsInterceptor { token })
        .retry_classifier(TooManyRequests)
        .build()
}

pub(crate) async fn content_md5(mut body: ByteStream) -> std::io::Result<String> {
    let mut hasher = Md5::new();
    while let Some(frame) = body.try_next().await? {
        hasher.update(frame);
    }
    Ok(base64::engine::general_purpose::STANDARD.encode(hasher.finalize()))
}

#[derive(Debug)]
pub(crate) struct GcsInterceptor {
    token: Token,
}

impl Intercept for GcsInterceptor {
    fn name(&self) -> &'static str {
        "GcsInterceptor"
    }

    fn modify_before_transmit(
        &self,
        context: &mut BeforeTransmitInterceptorContextMut<'_>,
        _runtime_components: &RuntimeComponents,
        _cfg: &mut ConfigBag,
    ) -> Result<(), BoxError> {
        let headers = context.request_mut().headers_mut();
        set_create_only(headers);
        rename_amz_metadata(headers)?;
        set_bearer(headers, &self.token)
    }
}

// How GCS treats `If-None-Match` on a write isn't documented.
fn set_create_only(headers: &mut Headers) {
    // lint:allow(funccomment) — without this, a retry after a lost success gets a 403
    if headers.remove("if-none-match").is_some() {
        headers.insert("x-goog-if-generation-match", "0");
    }
}

fn rename_amz_metadata(headers: &mut Headers) -> Result<(), BoxError> {
    let renames: Vec<(String, String, String)> = headers
        .iter()
        .filter_map(|(name, value)| {
            let suffix = name.strip_prefix(AMZ_META)?;
            Some((
                name.to_string(),
                format!("{GOOG_META}{suffix}"),
                value.to_string(),
            ))
        })
        .collect();
    for (name, renamed, value) in renames {
        headers.remove(&name);
        headers.try_insert(renamed, value)?;
    }
    Ok(())
}

fn set_bearer(headers: &mut Headers, token: &Token) -> Result<(), BoxError> {
    let bearer = format!("Bearer {}", token.0.expose_secret());
    // lint:allow(funccomment) — the error names no value, so the token can't reach logs
    headers
        .try_insert("authorization", bearer)
        .map_err(|_| BoxError::from("GCS bearer token is not a valid header value"))?;
    Ok(())
}

#[derive(Debug)]
pub(crate) struct TooManyRequests;

impl ClassifyRetry for TooManyRequests {
    fn classify_retry(&self, ctx: &InterceptorContext) -> RetryAction {
        match ctx.response() {
            Some(resp) if resp.status().as_u16() == HTTPCode::TOO_MANY_REQUESTS.as_u16() => {
                RetryAction::throttling_error()
            }
            _ => RetryAction::NoActionIndicated,
        }
    }

    fn name(&self) -> &'static str {
        "GcsTooManyRequests"
    }
}

#[cfg(test)]
#[path = "gcs_tests.rs"]
mod tests;
