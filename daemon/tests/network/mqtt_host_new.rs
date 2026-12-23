// internal crates
use super::*;

#[test]
fn accepts_subdomain() {
    MqttHost::new("mqtt.mirurobotics.com").unwrap();
}

#[test]
fn accepts_localhost() {
    MqttHost::new("localhost").unwrap();
}

#[test]
fn accepts_loopback_ipv4() {
    MqttHost::new("127.0.0.1").unwrap();
}

#[test]
fn accepts_exact_allowed_domain() {
    MqttHost::new("mirurobotics.com").unwrap();
}

#[test]
fn rejects_loopback_ipv6() {
    let err = MqttHost::new("::1").unwrap_err();
    assert!(
        err.contains("::1") || err.contains("not allowed"),
        "expected host-not-allowed message, got: {err}"
    );
}

#[test]
fn rejects_suffix_attack_no_leading_dot() {
    let err = MqttHost::new("evilmirurobotics.com").unwrap_err();
    assert!(
        err.contains("evilmirurobotics.com"),
        "expected host in message, got: {err}"
    );
}

#[test]
fn rejects_suffix_attack_wrong_end() {
    let err = MqttHost::new("mqtt.mirurobotics.com.attacker.com").unwrap_err();
    assert!(
        err.contains("attacker.com"),
        "expected attacker host in message, got: {err}"
    );
}

#[test]
fn rejects_private_ip() {
    let err = MqttHost::new("192.168.1.1").unwrap_err();
    assert!(
        err.contains("192.168.1.1"),
        "expected IP in message, got: {err}"
    );
}

#[test]
fn display_matches_as_str() {
    let host = MqttHost::new("mqtt.mirurobotics.com").unwrap();
    assert_eq!(format!("{host}"), "mqtt.mirurobotics.com");
    assert_eq!(format!("{host}"), host.as_str());
}

#[test]
fn default_is_valid_production_host() {
    let host = MqttHost::default();
    assert_eq!(host.as_str(), "mqtt.mirurobotics.com");
}

#[test]
fn deserialize_accepts_valid_host() {
    let host: MqttHost = serde_json::from_str("\"mqtt.mirurobotics.com\"").unwrap();
    assert_eq!(host.as_str(), "mqtt.mirurobotics.com");
}

#[test]
fn deserialize_rejects_invalid_host() {
    let err = serde_json::from_str::<MqttHost>("\"evilmirurobotics.com\"").unwrap_err();
    assert!(
        err.to_string().contains("evilmirurobotics.com"),
        "expected host in message, got: {err}"
    );
}

#[test]
fn deserialize_rejects_non_string_input() {
    let err = serde_json::from_str::<MqttHost>("42").unwrap_err();
    assert!(
        err.is_data() || err.to_string().contains("string"),
        "expected string-type error, got: {err}"
    );
}

#[test]
fn serialize_round_trip() {
    let host = MqttHost::new("mqtt.mirurobotics.com").unwrap();
    let json = serde_json::to_string(&host).unwrap();
    assert_eq!(json, "\"mqtt.mirurobotics.com\"");
}

#[test]
fn new_or_returns_constructed_host_on_valid_input() {
    let fallback = MqttHost::default();
    let host = MqttHost::new_or("mqtt.staging.mirurobotics.com", fallback);
    assert_eq!(host.as_str(), "mqtt.staging.mirurobotics.com");
}

#[test]
fn new_or_returns_fallback_on_invalid_input() {
    let fallback = MqttHost::new("mqtt.staging.mirurobotics.com").unwrap();
    let host = MqttHost::new_or("evilmirurobotics.com", fallback.clone());
    assert_eq!(host, fallback);
}
