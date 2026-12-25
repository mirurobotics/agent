// internal crates
use crate::provisioning::reprovision::*;

mod determine_reprovision_settings {
    use super::*;

    #[test]
    fn backend_host_appends_agent_v1_suffix() {
        let args = cli::ReprovisionArgs {
            backend_host: Some("custom.mirurobotics.com".to_string()),
            ..Default::default()
        };

        let settings = determine_settings(&args);

        assert_eq!(
            settings.backend.host.as_url(),
            "https://custom.mirurobotics.com/agent/v1"
        );
    }

    #[test]
    fn mqtt_broker_host_override() {
        let args = cli::ReprovisionArgs {
            mqtt_broker_host: Some("mqtt.custom.mirurobotics.com".to_string()),
            ..Default::default()
        };

        let settings = determine_settings(&args);

        assert_eq!(
            settings.mqtt_broker.host.as_str(),
            "mqtt.custom.mirurobotics.com"
        );
    }

    #[test]
    fn no_overrides_preserves_defaults() {
        let args = cli::ReprovisionArgs::default();
        let defaults = settings::Settings::default();

        let settings = determine_settings(&args);

        assert_eq!(settings.backend.host, defaults.backend.host);
        assert_eq!(settings.mqtt_broker.host, defaults.mqtt_broker.host);
    }

    #[test]
    fn invalid_backend_host_falls_back_to_default() {
        let args = cli::ReprovisionArgs {
            backend_host: Some("http://evil.example.com".to_string()),
            ..Default::default()
        };
        let defaults = settings::Settings::default();

        let settings = determine_settings(&args);

        assert_eq!(settings.backend.host, defaults.backend.host);
    }

    #[test]
    fn invalid_mqtt_broker_host_falls_back_to_default() {
        let args = cli::ReprovisionArgs {
            mqtt_broker_host: Some("evil.example.com".to_string()),
            ..Default::default()
        };
        let defaults = settings::Settings::default();

        let settings = determine_settings(&args);

        assert_eq!(settings.mqtt_broker.host, defaults.mqtt_broker.host);
    }
}
