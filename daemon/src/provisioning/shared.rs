// standard crates
use std::env;

// internal crates
use crate::disk::settings;
use crate::filesys::{self, files};
use crate::network::{BackendHost, MqttHost};
use crate::provisioning::errors::*;

// external crates
#[allow(unused_imports)]
use tracing::{debug, error, info, warn};

const TOKEN_ENV_VAR: &str = "MIRU_PROVISIONING_TOKEN";

pub(super) fn read_token_from_env() -> Result<String, ProvisionErr> {
    if let Ok(token) = env::var(TOKEN_ENV_VAR) {
        if !token.is_empty() {
            return Ok(token);
        }
    }
    error!("The {TOKEN_ENV_VAR} environment variable is not set");
    Err(ProvisionErr::MissingEnvVarErr(MissingEnvVarErr {
        name: TOKEN_ENV_VAR.to_string(),
        trace: crate::trace!(),
    }))
}

// tmp\ itself is installer-owned on Windows; delete only what provisioning wrote.
pub(super) async fn cleanup_temp_files(temp_files: &[&filesys::File]) {
    for file in temp_files {
        if let Err(err) = files::delete(file).await {
            debug_assert!(false, "failed to clean up temp file: {err}");
            warn!("failed to clean up temp file: {err}");
        }
    }
}

pub(super) fn determine_settings(
    backend_host: Option<&str>,
    mqtt_broker_host: Option<&str>,
) -> settings::Settings {
    let mut settings = settings::Settings::default();
    if let Some(host) = backend_host {
        settings.backend.host = BackendHost::new_or(host, BackendHost::default());
    }
    if let Some(host) = mqtt_broker_host {
        settings.mqtt_broker.host = MqttHost::new_or(host, MqttHost::default());
    }
    settings
}

#[cfg(test)]
#[path = "shared_tests.rs"]
mod tests;
