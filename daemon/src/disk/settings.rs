// internal crates
use crate::deserialize_warn;
use crate::logs::LogLevel;
use crate::network::{BackendHost, MqttHost};
use crate::server::{DEFAULT_ENABLE_SOCKET_SERVER, DEFAULT_ENABLE_TCP_SERVER, DEFAULT_TCP_PORT};

// external crates
use serde::{Deserialize, Serialize};
use tracing::error;

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Settings {
    pub log_level: LogLevel,
    pub backend: Backend,
    pub mqtt_broker: MQTTBroker,
    /// Unix socket listener for the local device API. On by default except on
    /// Windows, which has no Unix socket (see `DEFAULT_ENABLE_SOCKET_SERVER`).
    pub enable_socket_server: bool,
    /// Loopback TCP listener for the local device API. Independent of the Unix
    /// socket. On by default only on Windows (see `DEFAULT_ENABLE_TCP_SERVER`).
    pub enable_tcp_server: bool,
    pub tcp_server: TCPServer,
    pub enable_mqtt_worker: bool,
    pub enable_poller: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            log_level: LogLevel::Info,
            backend: Backend::default(),
            mqtt_broker: MQTTBroker::default(),
            enable_socket_server: DEFAULT_ENABLE_SOCKET_SERVER,
            enable_tcp_server: DEFAULT_ENABLE_TCP_SERVER,
            tcp_server: TCPServer::default(),
            enable_mqtt_worker: true,
            enable_poller: true,
        }
    }
}

#[derive(Deserialize)]
struct DeserializeSettings {
    log_level: Option<LogLevel>,
    backend: Option<Backend>,
    mqtt_broker: Option<MQTTBroker>,
    enable_socket_server: Option<bool>,
    enable_tcp_server: Option<bool>,
    tcp_server: Option<TCPServer>,
    enable_mqtt_worker: Option<bool>,
    enable_poller: Option<bool>,
}

impl<'de> Deserialize<'de> for Settings {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let defaults = Settings::default();

        let result = match DeserializeSettings::deserialize(deserializer) {
            Ok(settings) => settings,
            Err(err) => {
                error!("Error deserializing settings: {}", err);
                return Err(err);
            }
        };

        Ok(Settings {
            log_level: or_default(result.log_level, "log_level", defaults.log_level),
            backend: or_default(result.backend, "backend", defaults.backend),
            mqtt_broker: or_default(result.mqtt_broker, "mqtt_broker", defaults.mqtt_broker),
            enable_socket_server: or_default(
                result.enable_socket_server,
                "enable_socket_server",
                defaults.enable_socket_server,
            ),
            enable_tcp_server: or_default(
                result.enable_tcp_server,
                "enable_tcp_server",
                defaults.enable_tcp_server,
            ),
            tcp_server: or_default(result.tcp_server, "tcp_server", defaults.tcp_server),
            enable_mqtt_worker: or_default(
                result.enable_mqtt_worker,
                "enable_mqtt_worker",
                defaults.enable_mqtt_worker,
            ),
            enable_poller: or_default(
                result.enable_poller,
                "enable_poller",
                defaults.enable_poller,
            ),
        })
    }
}

fn or_default<T: std::fmt::Debug>(value: Option<T>, field: &str, default: T) -> T {
    value.unwrap_or_else(|| deserialize_warn!("settings", field, default))
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct TCPServer {
    /// Loopback TCP port. `0` lets the OS assign a port.
    pub port: u16,
}

impl Default for TCPServer {
    fn default() -> Self {
        Self {
            port: DEFAULT_TCP_PORT,
        }
    }
}

impl<'de> Deserialize<'de> for TCPServer {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct DeserializeTCPServer {
            port: Option<u16>,
        }

        let default = TCPServer::default();
        let result = match DeserializeTCPServer::deserialize(deserializer) {
            Ok(server) => server,
            Err(err) => {
                error!("Error deserializing tcp server: {}", err);
                return Err(err);
            }
        };
        Ok(TCPServer {
            port: result
                .port
                .unwrap_or_else(|| deserialize_warn!("tcp_server", "port", default.port)),
        })
    }
}

#[derive(Debug, Default, Serialize, PartialEq, Eq)]
pub struct Backend {
    pub host: BackendHost,
}

impl<'de> Deserialize<'de> for Backend {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct DeserializeBackend {
            host: Option<String>,
        }

        let default = Backend::default();

        let result = match DeserializeBackend::deserialize(deserializer) {
            Ok(backend) => backend,
            Err(err) => {
                error!("Error deserializing backend: {}", err);
                return Err(err);
            }
        };

        let raw = result.host.unwrap_or_else(|| {
            deserialize_warn!("backend", "host", default.host.as_str().to_string())
        });
        Ok(Backend {
            host: BackendHost::new_or(&raw, default.host),
        })
    }
}

#[derive(Debug, Serialize, PartialEq, Eq, Default)]
pub struct MQTTBroker {
    pub host: MqttHost,
}

impl<'de> Deserialize<'de> for MQTTBroker {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct DeserializeMQTTBroker {
            host: Option<String>,
        }

        let default = MQTTBroker::default();

        let result = match DeserializeMQTTBroker::deserialize(deserializer) {
            Ok(mqtt_broker) => mqtt_broker,
            Err(err) => {
                error!("error deserializing mqtt broker: {}", err);
                return Err(err);
            }
        };

        let raw = result.host.unwrap_or_else(|| {
            deserialize_warn!("mqtt_broker", "host", default.host.as_str().to_string())
        });
        let host = MqttHost::new_or(&raw, default.host);
        Ok(MQTTBroker { host })
    }
}
