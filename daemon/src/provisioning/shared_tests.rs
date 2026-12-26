// internal crates
use crate::filesys::{PathExt, WriteOptions};
use crate::provisioning::shared::*;
use crate::test_utils::filesys::dirs as test_dirs;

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

mod cleanup_temp_files {
    use super::*;

    #[tokio::test]
    async fn a_failed_delete_does_not_stop_the_rest() {
        let dir = test_dirs::temp("cleanup_temp_files").unwrap();
        let undeletable = filesys::File::new(dir.path().clone());
        let deletable = dir.file("settings.json");
        files::write_string(&deletable, "{}", WriteOptions::default())
            .await
            .unwrap();

        cleanup_temp_files(&[&undeletable, &deletable]).await;

        assert!(!deletable.exists());
    }
}

mod determine_settings {
    use super::*;

    const DEFAULT_BACKEND: &str = "api.mirurobotics.com";
    const DEFAULT_BROKER: &str = "mqtt.mirurobotics.com";
    const BACKEND: &str = "custom.mirurobotics.com";
    const BROKER: &str = "mqtt.custom.mirurobotics.com";
    const INVALID: &str = "evil.example.com";

    #[test]
    fn each_valid_host_overrides_its_own_default() {
        let cases = [
            (None, None, DEFAULT_BACKEND, DEFAULT_BROKER),
            (Some(BACKEND), None, BACKEND, DEFAULT_BROKER),
            (None, Some(BROKER), DEFAULT_BACKEND, BROKER),
            (Some(BACKEND), Some(BROKER), BACKEND, BROKER),
            (Some(INVALID), Some(BROKER), DEFAULT_BACKEND, BROKER),
            (Some(BACKEND), Some(INVALID), BACKEND, DEFAULT_BROKER),
        ];
        for (backend_host, mqtt_broker_host, backend, broker) in cases {
            let expected = settings::Settings {
                backend: settings::Backend {
                    host: BackendHost::new(backend).unwrap(),
                },
                mqtt_broker: settings::MQTTBroker {
                    host: MqttHost::new(broker).unwrap(),
                },
                ..Default::default()
            };
            assert_eq!(
                expected,
                determine_settings(backend_host, mqtt_broker_host),
                "{backend_host:?}, {mqtt_broker_host:?}"
            );
        }
    }
}
