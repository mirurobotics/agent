// internal crates
use crate::deserialize_error;
use backend_api::models as backend_client;

// external crates
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde::Serialize;
use tracing::error;
use uuid::Uuid;

// =============================== CONFIG INSTANCE ================================= //
pub type CfgInstID = String;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ConfigInstance {
    pub id: String,
    pub config_type_name: String,
    pub filepath: String,
    pub created_at: DateTime<Utc>,
    pub config_schema_id: String,
    pub config_type_id: String,
}

impl Default for ConfigInstance {
    fn default() -> Self {
        Self {
            id: format!("unknown-{}", Uuid::new_v4()),
            config_type_name: String::new(),
            filepath: format!("unknown-{}", Uuid::new_v4()),
            created_at: DateTime::<Utc>::UNIX_EPOCH,
            config_schema_id: format!("unknown-{}", Uuid::new_v4()),
            config_type_id: format!("unknown-{}", Uuid::new_v4()),
        }
    }
}

impl From<backend_client::ConfigInstance> for ConfigInstance {
    fn from(cfg_inst: backend_client::ConfigInstance) -> ConfigInstance {
        ConfigInstance {
            id: cfg_inst.id,
            config_type_name: cfg_inst.config_type_name,
            filepath: cfg_inst.filepath,
            created_at: cfg_inst
                .created_at
                .parse::<DateTime<Utc>>()
                .unwrap_or_else(|err| {
                    error!("Error parsing created_at: {}", err);
                    DateTime::<Utc>::UNIX_EPOCH
                }),
            config_schema_id: cfg_inst.config_schema_id,
            config_type_id: cfg_inst.config_type_id,
        }
    }
}

impl<'de> Deserialize<'de> for ConfigInstance {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        pub struct DeserializeConfigInstance {
            id: String,
            config_type_name: String,
            filepath: String,
            created_at: Option<DateTime<Utc>>,
            config_schema_id: String,
            config_type_id: String,
        }

        let result = match DeserializeConfigInstance::deserialize(deserializer) {
            Ok(cfg_inst) => cfg_inst,
            Err(err) => {
                error!("Error deserializing config instance: {}", err);
                return Err(err);
            }
        };

        let default = ConfigInstance::default();

        let created_at = result.created_at.unwrap_or_else(|| {
            deserialize_error!("config_instance", "created_at", default.created_at)
        });

        Ok(ConfigInstance {
            id: result.id,
            config_type_name: result.config_type_name,
            filepath: result.filepath,
            created_at,
            config_schema_id: result.config_schema_id,
            config_type_id: result.config_type_id,
        })
    }
}
