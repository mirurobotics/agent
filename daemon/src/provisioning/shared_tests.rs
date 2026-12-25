// internal crates
use crate::provisioning::shared::*;

// external crates
use serial_test::serial;

mod read_token_from_env {
    use super::*;

    #[test]
    #[serial]
    fn returns_token_when_set() {
        env::set_var("MIRU_PROVISIONING_TOKEN", "test-token-123");
        let result = read_token_from_env();
        assert_eq!(result.unwrap(), "test-token-123");
        env::remove_var("MIRU_PROVISIONING_TOKEN");
    }

    #[test]
    #[serial]
    fn returns_error_when_not_set() {
        env::remove_var("MIRU_PROVISIONING_TOKEN");
        let result = read_token_from_env();
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(
            matches!(err, ProvisionErr::MissingEnvVarErr(ref e) if e.name == "MIRU_PROVISIONING_TOKEN"),
            "expected MissingEnvVarErr, got: {err:?}"
        );
    }

    #[test]
    #[serial]
    fn returns_error_when_empty() {
        env::set_var("MIRU_PROVISIONING_TOKEN", "");
        let result = read_token_from_env();
        env::remove_var("MIRU_PROVISIONING_TOKEN");
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(
            matches!(err, ProvisionErr::MissingEnvVarErr(ref e) if e.name == "MIRU_PROVISIONING_TOKEN"),
            "expected MissingEnvVarErr, got: {err:?}"
        );
    }
}

mod determine_settings {
    use super::*;

    #[test]
    fn valid_hosts_override_defaults() {
        let settings = determine_settings(
            Some("custom.mirurobotics.com"),
            Some("mqtt.custom.mirurobotics.com"),
        );

        let expected = settings::Settings {
            backend: settings::Backend {
                host: BackendHost::new("custom.mirurobotics.com").unwrap(),
            },
            mqtt_broker: settings::MQTTBroker {
                host: MqttHost::new("mqtt.custom.mirurobotics.com").unwrap(),
            },
            ..Default::default()
        };
        assert_eq!(expected, settings);
    }

    #[test]
    fn missing_or_invalid_hosts_keep_defaults() {
        let cases = [
            ("missing", None, None),
            (
                "invalid",
                Some("http://evil.example.com"),
                Some("evil.example.com"),
            ),
        ];
        for (name, backend_host, mqtt_broker_host) in cases {
            let settings = determine_settings(backend_host, mqtt_broker_host);
            assert_eq!(settings::Settings::default(), settings, "{name}");
        }
    }
}
