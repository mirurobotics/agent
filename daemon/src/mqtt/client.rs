// standard crates
use std::future::Future;
use std::time::Duration;

// internal crates
use crate::mqtt::{
    errors::*,
    options::{Options, Protocol, Timeouts},
};
use crate::trace;

// external crates
use chrono::{DateTime, Utc};
use rumqttc::{AsyncClient, Event, EventLoop, MqttOptions, QoS, TlsConfiguration, Transport};
use secrecy::ExposeSecret;

pub struct Publish<'a> {
    pub topic: &'a str,
    pub qos: QoS,
    pub retained: bool,
    pub payload: &'a [u8],
}

pub trait ClientI: Send + Sync {
    fn publish(&self, msg: Publish<'_>) -> impl Future<Output = Result<(), MQTTError>> + Send;

    fn subscribe(
        &self,
        topic: &str,
        qos: QoS,
    ) -> impl Future<Output = Result<(), MQTTError>> + Send;

    fn unsubscribe(&self, topic: &str) -> impl Future<Output = Result<(), MQTTError>> + Send;

    fn disconnect(&self) -> impl Future<Output = Result<(), MQTTError>> + Send;
}

pub struct Client {
    pub created_at: DateTime<Utc>,
    pub(crate) client: AsyncClient,
    pub(crate) timeouts: Timeouts,
}

impl Client {
    pub fn new(options: &Options) -> (Self, EventLoop) {
        let mut mqtt_options = MqttOptions::new(
            &options.client_id,
            options.connect_address.broker().as_str(),
            options.connect_address.port(),
        );

        mqtt_options.set_keep_alive(options.keep_alive);
        mqtt_options.set_credentials(
            &options.credentials.username,
            options.credentials.password.expose_secret(),
        );

        match options.connect_address.protocol() {
            Protocol::TCP => {
                mqtt_options.set_transport(Transport::Tcp);
            }
            Protocol::SSL => {
                // Use native-tls (OpenSSL on Linux) rather than rustls to avoid
                // pulling in rustls-webpki 0.102.x (RUSTSEC-2026-0098 /
                // RUSTSEC-2026-0099). `TlsConfiguration::Native` defers to
                // `native_tls::TlsConnector::new()` inside rumqttc, which loads
                // the system trust store — matching the prior rustls-native-certs
                // behaviour.
                mqtt_options.set_transport(Transport::tls_with_config(TlsConfiguration::Native));
            }
        }

        let (client, eventloop) = AsyncClient::new(mqtt_options, options.capacity);

        (
            Self {
                created_at: Utc::now(),
                client,
                timeouts: options.timeouts,
            },
            eventloop,
        )
    }
}

impl ClientI for Client {
    async fn publish(&self, msg: Publish<'_>) -> Result<(), MQTTError> {
        with_timeout(
            self.timeouts.publish,
            self.client
                .publish(msg.topic, msg.qos, msg.retained, msg.payload),
            "Publish timeout",
            |err| {
                MQTTError::PublishErr(PublishErr {
                    source: err,
                    trace: trace!(),
                })
            },
        )
        .await
    }

    async fn subscribe(&self, topic: &str, qos: QoS) -> Result<(), MQTTError> {
        with_timeout(
            self.timeouts.subscribe,
            self.client.subscribe(topic, qos),
            "Subscribe timeout",
            |err| {
                MQTTError::SubscribeErr(SubscribeErr {
                    source: err,
                    trace: trace!(),
                })
            },
        )
        .await
    }

    async fn unsubscribe(&self, topic: &str) -> Result<(), MQTTError> {
        with_timeout(
            self.timeouts.unsubscribe,
            self.client.unsubscribe(topic),
            "Unsubscribe timeout",
            |err| {
                MQTTError::UnsubscribeErr(UnsubscribeErr {
                    source: err,
                    trace: trace!(),
                })
            },
        )
        .await
    }

    async fn disconnect(&self) -> Result<(), MQTTError> {
        with_timeout(
            self.timeouts.disconnect,
            self.client.disconnect(),
            "Disconnect timeout",
            |err| {
                MQTTError::DisconnectErr(DisconnectErr {
                    source: err,
                    trace: trace!(),
                })
            },
        )
        .await
    }
}

pub async fn poll(eventloop: &mut EventLoop) -> Result<Event, MQTTError> {
    eventloop.poll().await.map_err(|err| {
        match err {
            // poor network connection errors
            rumqttc::ConnectionError::NetworkTimeout
            | rumqttc::ConnectionError::Io(_)
            | rumqttc::ConnectionError::MqttState(rumqttc::StateError::AwaitPingResp)
            | rumqttc::ConnectionError::FlushTimeout
            | rumqttc::ConnectionError::NotConnAck(_) => {
                MQTTError::NetworkConnectionErr(NetworkConnectionErr {
                    source: err,
                    trace: trace!(),
                })
            }

            // mqtt broker rejected the authentication
            rumqttc::ConnectionError::ConnectionRefused(_) => {
                MQTTError::AuthenticationErr(AuthenticationErr {
                    source: err,
                    trace: trace!(),
                })
            }

            // all other errors
            _ => MQTTError::PollErr(PollErr {
                source: err,
                trace: trace!(),
            }),
        }
    })
}

async fn with_timeout<F>(
    duration: Duration,
    future: F,
    timeout_msg: &str,
    map_err: impl FnOnce(rumqttc::ClientError) -> MQTTError,
) -> Result<(), MQTTError>
where
    F: Future<Output = Result<(), rumqttc::ClientError>>,
{
    tokio::time::timeout(duration, future)
        .await
        .map_err(|_| {
            MQTTError::TimeoutErr(TimeoutErr {
                msg: timeout_msg.to_string(),
                trace: trace!(),
            })
        })?
        .map_err(map_err)
}
