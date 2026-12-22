// internal crates
use crate::deserialize_error;
use crate::models::{FileRuleID, Os};
use backend_api::models as backend_client;

// external crates
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

// ================================ RELEASE ========================================= //
pub type ReleaseID = String;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Release {
    pub id: String,
    pub version: String,
    pub git_commit_id: Option<String>,
    pub os: Os,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub file_rule_ids: Vec<FileRuleID>,
}

impl Default for Release {
    fn default() -> Self {
        Self {
            id: format!("unknown-{}", Uuid::new_v4()),
            version: String::new(),
            git_commit_id: None,
            os: Os::HOST,
            created_at: DateTime::<Utc>::UNIX_EPOCH,
            updated_at: DateTime::<Utc>::UNIX_EPOCH,
            file_rule_ids: Vec::new(),
        }
    }
}

impl Release {
    pub fn from_backend(
        release: backend_client::Release,
        file_rule_ids: Vec<FileRuleID>,
    ) -> Release {
        Release {
            id: release.id,
            version: release.version,
            git_commit_id: release.git_commit_id,
            os: (&release.os).into(),
            created_at: release
                .created_at
                .parse::<DateTime<Utc>>()
                .unwrap_or(DateTime::<Utc>::UNIX_EPOCH),
            updated_at: release
                .updated_at
                .parse::<DateTime<Utc>>()
                .unwrap_or(DateTime::<Utc>::UNIX_EPOCH),
            file_rule_ids,
        }
    }
}

impl<'de> Deserialize<'de> for Release {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        pub struct DeserializeRelease {
            id: String,
            version: String,
            git_commit_id: Option<String>,
            // lint:allow(funccomment) — releases cached before os existed have none
            #[serde(default)]
            os: Option<Os>,
            created_at: Option<DateTime<Utc>>,
            updated_at: Option<DateTime<Utc>>,
            #[serde(default)]
            file_rule_ids: Vec<FileRuleID>,
        }

        let result = DeserializeRelease::deserialize(deserializer)?;
        let default = Release::default();

        Ok(Release {
            id: result.id,
            version: result.version,
            git_commit_id: result.git_commit_id,
            os: result.os.unwrap_or(Os::HOST),
            created_at: result
                .created_at
                .unwrap_or_else(|| deserialize_error!("release", "created_at", default.created_at)),
            updated_at: result
                .updated_at
                .unwrap_or_else(|| deserialize_error!("release", "updated_at", default.updated_at)),
            file_rule_ids: result.file_rule_ids,
        })
    }
}
