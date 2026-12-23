// standard crates
use std::time::SystemTime;

// internal crates
use crate::data_uploads::scan::state::*;
use crate::models::{FileRuleSource, FileRuleUpload};

#[path = "state_rule_state_tests.rs"]
mod rule_state;

#[path = "state_ledger_tests.rs"]
mod ledger;

const HASH_AAAA: &str = "sha256:61be55a8e2f6b4e172338bddf184d6dbee29c98853e0a0485ecee7f27b9af0b4";

fn config(dpl_id: &str, rule_id: &str, glob: &str, window: i64) -> Config {
    Config {
        deployment: deployment(dpl_id),
        rule: rule(rule_id, glob, window),
    }
}

fn deployment(id: &str) -> Deployment {
    Deployment {
        id: id.to_string(),
        ..Default::default()
    }
}

fn rule(rule_id: &str, glob: &str, window: i64) -> FileRule {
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

fn stable_file(file: File, first_observed_at: DateTime<Utc>) -> StableFile {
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

fn observation(file: File) -> Observation {
    Observation {
        file,
        timestamp: ts(1000),
        size: 4,
        mtime: SystemTime::UNIX_EPOCH,
        deployment_id: "d".to_string(),
        file_rule_id: "r1".to_string(),
    }
}

fn ts(secs: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(secs, 0).unwrap()
}

mod observation {
    use super::*;

    // external crates
    use std::time::Duration;

    #[test]
    fn equal_metadata_equal() {
        let file = File::new("/none/a.mcap");
        let a = obs(file.clone());
        let b = obs(file);
        assert!(a.equal_metadata(&b));
    }

    #[test]
    fn equal_metadata_size_differs() {
        let file = File::new("/none/a.mcap");
        let a = obs(file.clone());
        let mut b = obs(file);
        b.size += 1;
        assert!(!a.equal_metadata(&b));
    }

    #[test]
    fn equal_metadata_mtime_differs() {
        let file = File::new("/none/a.mcap");
        let a = obs(file.clone());
        let mut b = obs(file);
        b.mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1);
        assert!(!a.equal_metadata(&b));
    }

    fn obs(file: File) -> Observation {
        Observation {
            file,
            timestamp: ts(1000),
            size: 4,
            mtime: SystemTime::UNIX_EPOCH,
            deployment_id: "d".to_string(),
            file_rule_id: "r1".to_string(),
        }
    }
}

mod candidate {
    use super::*;

    #[test]
    fn holds_single_observation() {
        let file = File::new("/none/x.mcap");
        let obs = observation(file.clone());
        let cand = Candidate {
            file: file.clone(),
            first_obs: obs.clone(),
        };

        assert_eq!(cand.file, file);
        assert_eq!(cand.first_obs, obs);
    }
}

mod persistence {
    use super::*;

    #[test]
    fn snapshot_round_trips_serde_json() {
        let original = ScannerSnapshot {
            rules: HashMap::from([("r1".to_string(), populated_state())]),
            deployed: HashSet::from(["r1".to_string()]),
        };
        let json = serde_json::to_string(&original).unwrap();
        let back: ScannerSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(back, original);
    }

    #[test]
    fn patch_replaces_whole_value() {
        let mut old = ScannerSnapshot {
            rules: HashMap::from([("r1".to_string(), populated_state())]),
            deployed: HashSet::from(["r1".to_string()]),
        };
        let new = ScannerSnapshot {
            rules: HashMap::from([(
                "r2".to_string(),
                RuleState::new(config("d2", "r2", "/none/*.mcap", 0)),
            )]),
            deployed: HashSet::from(["r2".to_string()]),
        };
        old.patch(new.clone());
        assert_eq!(old, new);

        old.patch(ScannerSnapshot::default());
        assert_eq!(old, ScannerSnapshot::default());
    }

    fn populated_state() -> RuleState {
        let file = File::new("/none/p.mcap");
        let mut state = RuleState::new(config("d", "r1", "/none/*.mcap", 10));
        state
            .preexisting
            .insert(file.clone(), observation(file.clone()));
        state.candidates.insert(
            file.clone(),
            Candidate {
                file: file.clone(),
                first_obs: observation(file.clone()),
            },
        );
        state
            .ledger
            .insert(file.clone(), vec![stable_file(file, ts(1000))]);
        state
    }
}
