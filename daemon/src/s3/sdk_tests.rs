// standard crates
use std::time::Duration;

// internal crates
use crate::s3::{aws, gcs, sdk::*, Config, Credentials};

// external crates
use aws_smithy_runtime_api::client::http::{HttpClient, HttpConnectorSettings};
use aws_smithy_runtime_api::client::runtime_components::RuntimeComponentsBuilder;

mod http_client {
    use super::*;

    #[tokio::test]
    async fn http_client_builds_a_connector() {
        let time_source = aws_sdk_s3::Config::builder().build().time_source();
        let components = RuntimeComponentsBuilder::for_tests()
            .with_time_source(time_source)
            .build()
            .unwrap();
        let settings = HttpConnectorSettings::builder()
            .connect_timeout(Duration::from_secs(15))
            .build();
        let _connector = http_client().http_connector(&settings, &components);
    }
}

mod base_config {
    use super::*;

    #[test]
    fn aws_and_gcs_carry_timeouts_and_stall_protection() {
        let cfg = Config {
            creds: Credentials {
                access_key_id: "AKIA_TEST".to_string(),
                secret_access_key: "secret".to_string(),
                session_token: "session".to_string(),
            },
            region: "us-west-2".to_string(),
        };
        let token = gcs::Token::new("gcs-token").unwrap();
        let timeouts = TimeoutConfig::builder()
            .connect_timeout(Duration::from_secs(15))
            .operation_timeout(Duration::from_secs(60))
            .build();

        for (name, config) in [
            ("aws", aws::config(cfg, http_client(), false)),
            ("gcs", gcs::config(token, http_client())),
        ] {
            assert_eq!(config.timeout_config(), Some(&timeouts), "{name}");
            let ssp = config
                .stalled_stream_protection()
                .expect("stall protection configured");
            assert!(ssp.upload_enabled(), "{name}");
            assert_eq!(ssp.grace_period(), Duration::from_secs(60), "{name}");
        }
    }
}
