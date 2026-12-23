// standard crates
use std::time::SystemTime;

// internal crates
use crate::data_uploads::scan::state::{Config, Observation, StableFile};
use crate::filesys::{Dir, File, PathExt};
use crate::models::{Deployment, FileRule, FileRuleSource, FileRuleUpload};

// external crates
use chrono::{DateTime, Utc};

pub(super) const HASH_AAAA: &str =
    "sha256:61be55a8e2f6b4e172338bddf184d6dbee29c98853e0a0485ecee7f27b9af0b4";

pub(super) fn config(dpl_id: &str, rule_id: &str, glob: &str, window: i64) -> Config {
    Config {
        deployment: deployment(dpl_id),
        rule: upload_rule(rule_id, glob, window),
    }
}

pub(super) fn deployment(id: &str) -> Deployment {
    Deployment {
        id: id.to_string(),
        ..Default::default()
    }
}

pub(super) fn upload_rule(rule_id: &str, glob: &str, window: i64) -> FileRule {
    FileRule {
        id: rule_id.to_string(),
        upload: Some(FileRuleUpload {
            upload_collection_id: format!("{rule_id}-coll"),
            ..Default::default()
        }),
        source: FileRuleSource {
            glob: glob.to_string(),
            stability_window_secs: window,
        },
        ..Default::default()
    }
}

pub(super) fn mcap_glob(dir: &Dir) -> String {
    format!("{}/*.mcap", dir.path().display())
}

pub(super) fn stable_file(file: File, first_observed_at: DateTime<Utc>) -> StableFile {
    StableFile {
        file,
        size: 4,
        digest: HASH_AAAA.to_string(),
        mtime: ts(0),
        mtime_aliases: vec![],
        first_observed_at,
        last_observed_at: first_observed_at,
        deployment_id: "d".to_string(),
        file_rule_id: "r1".to_string(),
    }
}

pub(super) fn bare_observation(file: File) -> Observation {
    Observation {
        file,
        timestamp: ts(1000),
        size: 4,
        mtime: SystemTime::UNIX_EPOCH,
        deployment_id: "d".to_string(),
        file_rule_id: "r1".to_string(),
    }
}

pub(super) fn ts(secs: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(secs, 0).unwrap()
}
