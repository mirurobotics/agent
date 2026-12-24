// standard crates
use std::collections::HashMap;
use std::time::Duration;

// internal crates
use crate::mocks::mqtt_client as mock;
use crate::test_utils::mqtt as test_mqtt;
use miru_daemon::errors::Error;
use miru_daemon::mqtt::client::{poll, Publish};
use miru_daemon::mqtt::options::{ConnectAddress, Credentials, Options, Protocol, Timeouts};
use miru_daemon::mqtt::{ClientI, Connection, MQTTError};
use miru_daemon::network::MqttHost;

// external crates
use rumqttc::QoS;
use secrecy::SecretString;

#[tokio::test]
async fn test_mqtt_client() {
    let mut auth = HashMap::new();
    auth.insert("test_user".to_string(), "test_pass".to_string());
    let _broker = mock::run_broker(18831, Some(auth));

    let options = Options::new(Credentials {
        username: "test_user".to_string(),
        password: SecretString::from("test_pass"),
    })
    .with_connect_address(
        ConnectAddress::new(MqttHost::new("127.0.0.1").unwrap(), Protocol::TCP, 18831).unwrap(),
    );

    let mut connection = Connection::new(&options);
    let client = connection.client;

    let topic = "a/unique/topic/string/for/miru";

    client.subscribe(topic, QoS::AtLeastOnce).await.unwrap();

    let payload = "test";
    client
        .publish(Publish {
            topic,
            qos: QoS::AtLeastOnce,
            retained: false,
            payload: payload.as_bytes(),
        })
        .await
        .unwrap();

    poll(&mut connection.eventloop).await.unwrap();

    client.unsubscribe(topic).await.unwrap();

    client.disconnect().await.unwrap();
}

#[tokio::test]
async fn invalid_broker_url() {
    let options = mqtt_options();

    let mut connection = Connection::new(&options);

    let err = poll(&mut connection.eventloop).await.unwrap_err();
    assert!(matches!(err, MQTTError::NetworkConnectionErr(_)));
    assert!(err.is_network_conn_err());
}

#[tokio::test]
async fn invalid_username_or_password() {
    let bad_credentials = 0x04;
    let _handle = mock::run_rejecting_broker(18832, bad_credentials).await;

    let options = Options::new(Credentials {
        username: "wrong_user".to_string(),
        password: SecretString::from("wrong_pass"),
    })
    .with_connect_address(
        ConnectAddress::new(MqttHost::new("127.0.0.1").unwrap(), Protocol::TCP, 18832).unwrap(),
    );

    let mut connection = Connection::new(&options);

    let err = poll(&mut connection.eventloop).await.unwrap_err();
    assert!(matches!(err, MQTTError::AuthenticationErr(_)));
    assert!(err.is_authentication_error());
}

// No broker needed for the tests below — they exercise client-side error paths only.
#[tokio::test]
async fn publish_err() {
    let connection = Connection::new(&mqtt_options());
    drop(connection.eventloop);

    let err = connection
        .client
        .publish(Publish {
            topic: "test",
            qos: QoS::AtLeastOnce,
            retained: false,
            payload: b"test",
        })
        .await
        .unwrap_err();
    assert!(matches!(err, MQTTError::PublishErr(_)));
    assert!(err.is_network_conn_err());
}

#[tokio::test]
async fn subscribe_err() {
    let connection = Connection::new(&mqtt_options());
    drop(connection.eventloop);

    let err = connection
        .client
        .subscribe("test", QoS::AtLeastOnce)
        .await
        .unwrap_err();
    assert!(matches!(err, MQTTError::SubscribeErr(_)));
    assert!(err.is_network_conn_err());
}

#[tokio::test]
async fn unsubscribe_err() {
    let connection = Connection::new(&mqtt_options());
    drop(connection.eventloop);

    let err = connection.client.unsubscribe("test").await.unwrap_err();
    assert!(matches!(err, MQTTError::UnsubscribeErr(_)));
    assert!(err.is_network_conn_err());
}

#[tokio::test]
async fn disconnect_err() {
    let connection = Connection::new(&mqtt_options());
    drop(connection.eventloop);

    let err = connection.client.disconnect().await.unwrap_err();
    assert!(matches!(err, MQTTError::DisconnectErr(_)));
    assert!(err.is_network_conn_err());
}

#[tokio::test]
async fn publish_timeout() {
    let mut options = mqtt_options().with_timeouts(Timeouts {
        publish: Duration::from_millis(10),
        ..Timeouts::default()
    });
    options.capacity = 1;

    let connection = Connection::new(&options);
    let client = connection.client;

    client
        .publish(Publish {
            topic: "test",
            qos: QoS::AtLeastOnce,
            retained: false,
            payload: b"test",
        })
        .await
        .unwrap();

    let err = client
        .publish(Publish {
            topic: "test",
            qos: QoS::AtLeastOnce,
            retained: false,
            payload: b"test",
        })
        .await
        .unwrap_err();
    assert!(matches!(err, MQTTError::TimeoutErr(_)));
    assert!(err.is_network_conn_err());
}

fn mqtt_options() -> Options {
    test_mqtt::options().with_connect_address(
        ConnectAddress::new(MqttHost::new("127.0.0.1").unwrap(), Protocol::TCP, 1).unwrap(),
    )
}
