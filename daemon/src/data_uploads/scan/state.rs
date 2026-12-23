// standard crates
use std::collections::{HashMap, HashSet};

// internal crates
use crate::filesys::{state_file::StateFile, File};
use crate::models::{Deployment, FileRule, FileRuleID, Patch};

// external crates
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuleState {
    pub(crate) cfg: Config,
    pub(crate) preexisting: HashMap<File, Observation>,
    pub(crate) candidates: HashMap<File, Candidate>,
    pub(crate) ledger: HashMap<File, Vec<StableFile>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub deployment: Deployment,
    pub rule: FileRule,
}

impl RuleState {
    pub(crate) fn new(cfg: Config) -> Self {
        Self {
            cfg,
            preexisting: HashMap::new(),
            candidates: HashMap::new(),
            ledger: HashMap::new(),
        }
    }

    pub(crate) fn rule(&self) -> &FileRule {
        &self.cfg.rule
    }

    #[cfg(test)]
    pub(crate) fn ledger_count(&self) -> usize {
        self.ledger.len()
    }

    pub(crate) fn has_candidates(&self) -> bool {
        !self.candidates.is_empty()
    }

    pub(crate) fn is_candidate(&self, file: &File) -> bool {
        self.candidates.contains_key(file)
    }

    pub(crate) fn is_preexisting(&self, obs: &Observation) -> bool {
        self.preexisting
            .get(&obs.file)
            .is_some_and(|preexisting| preexisting.equal_metadata(obs))
    }

    pub(crate) fn is_latest_ledger_entry(&self, obs: &Observation) -> bool {
        self.ledger
            .get(&obs.file)
            .and_then(|entries| entries.last())
            .is_some_and(|latest| latest.equal_metadata(obs))
    }

    pub(crate) fn latest_ledger_entry_mut(&mut self, file: &File) -> Option<&mut StableFile> {
        self.ledger
            .get_mut(file)
            .and_then(|entries| entries.last_mut())
    }

    pub(crate) fn prune_ledger(&mut self, retain: &[File], threshold: usize) {
        if self.ledger.len() < threshold {
            return;
        }
        let to_retain: HashSet<&File> = retain.iter().collect();
        self.ledger.retain(|file, _| to_retain.contains(file));
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observation {
    pub file: File,
    pub timestamp: DateTime<Utc>,
    pub size: u64,
    pub mtime: std::time::SystemTime,
    pub deployment_id: String,
    pub file_rule_id: String,
}

impl Observation {
    pub fn equal_metadata(&self, other: &Observation) -> bool {
        self.size == other.size && self.mtime == other.mtime
    }
}

// A file that is a candidate for upload. Holds the single observation taken at
// discovery; re-discovery of a tracked candidate is skipped (see
// `RuleState::is_candidate`), so a candidate never accumulates a second observation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub file: File,
    pub first_obs: Observation,
}

// A file that has been determined stable enough for upload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StableFile {
    pub file: File,
    pub size: u64,
    pub digest: String,
    pub mtime: DateTime<Utc>,
    pub mtime_aliases: Vec<DateTime<Utc>>,
    pub first_observed_at: DateTime<Utc>,
    pub last_observed_at: DateTime<Utc>,
    pub deployment_id: String,
    pub file_rule_id: String,
}

impl StableFile {
    pub fn equal_metadata(&self, other: &Observation) -> bool {
        self.size == other.size && self.has_mtime(other)
    }

    pub fn has_mtime(&self, other: &Observation) -> bool {
        let other_mtime = DateTime::<Utc>::from(other.mtime);
        self.mtime_aliases.contains(&other_mtime) || self.mtime == other_mtime
    }

    // adds the mtime alias to the stable file if it is not already present
    pub fn push_mtime_alias(&mut self, mtime: DateTime<Utc>) {
        if self.mtime == mtime || self.mtime_aliases.contains(&mtime) {
            return;
        }
        self.mtime_aliases.push(mtime);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScannerSnapshot {
    pub(crate) rules: HashMap<FileRuleID, RuleState>,
    pub(crate) deployed: HashSet<FileRuleID>,
}

impl Patch<ScannerSnapshot> for ScannerSnapshot {
    fn patch(&mut self, patch: ScannerSnapshot) {
        *self = patch;
    }
}

pub type ScanSnapshotFile = StateFile<ScannerSnapshot, ScannerSnapshot>;

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
