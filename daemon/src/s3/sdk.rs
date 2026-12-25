//! The aws-sdk-s3 settings every [`Store`](crate::s3::Store) shares, for AWS S3
//! and GCS alike.

// standard crates
use std::time::Duration;

// external crates
use aws_sdk_s3::config::timeout::TimeoutConfig;
use aws_sdk_s3::config::{BehaviorVersion, SharedHttpClient, StalledStreamProtectionConfig};
use aws_smithy_http_client::{proxy, tls, Builder, ConnectorBuilder};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

const STALL_GRACE: Duration = Duration::from_secs(60);

const CALL_TIMEOUT: Duration = Duration::from_secs(60);

// Completing a large multipart upload can take minutes.
pub(super) const COMPLETE_TIMEOUT: Duration = Duration::from_secs(600);

// The abort is best-effort cleanup, so it gives up early.
pub(super) const ABORT_TIMEOUT: Duration = Duration::from_secs(10);

const MIN_UPLOAD_BYTES_PER_SEC: u64 = 64 * 1024;

// Stall protection ends with the last frame, so this ends a call whose response never comes.
pub(super) fn upload_timeout(len: u64) -> Duration {
    CALL_TIMEOUT + Duration::from_secs(len.div_ceil(MIN_UPLOAD_BYTES_PER_SEC))
}

pub(super) fn timeout(limit: Duration) -> aws_sdk_s3::config::Builder {
    let timeouts = TimeoutConfig::builder().operation_timeout(limit).build();
    aws_sdk_s3::Config::builder().timeout_config(timeouts)
}

/// Shared by every store so uploads reuse connections; mirrors the SDK default client.
pub fn http_client() -> SharedHttpClient {
    Builder::new().build_with_connector_fn(|settings, components| {
        let provider = tls::Provider::Rustls(tls::rustls_provider::CryptoMode::AwsLc);
        let mut conn = ConnectorBuilder::default().tls_provider(provider);
        conn.set_connector_settings(settings.cloned());
        if let Some(components) = components {
            conn.set_sleep_impl(components.sleep_impl());
        }
        conn.set_proxy_config(Some(proxy::ProxyConfig::from_env()));
        conn.build()
    })
}

pub(super) fn base_config(http_client: SharedHttpClient) -> aws_sdk_s3::config::Builder {
    let timeouts = TimeoutConfig::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .operation_timeout(CALL_TIMEOUT)
        .build();
    aws_sdk_s3::Config::builder()
        .behavior_version(BehaviorVersion::latest())
        .http_client(http_client)
        .timeout_config(timeouts)
        .stalled_stream_protection(
            StalledStreamProtectionConfig::enabled()
                .grace_period(STALL_GRACE)
                .build(),
        )
}

#[cfg(test)]
#[path = "sdk_tests.rs"]
mod tests;
