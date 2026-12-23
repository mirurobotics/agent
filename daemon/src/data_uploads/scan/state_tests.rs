// standard crates
use std::time::SystemTime;

// internal crates
use crate::data_uploads::scan::{state::*, state_fixtures::*};

#[path = "state_rule_state_tests.rs"]
mod rule_state;

#[path = "state_ledger_tests.rs"]
mod ledger;

mod observation {
    use super::*;

    // external crates
    use std::time::Duration;

    #[test]
    fn equal_metadata_equal() {
        let file = File::new("/none/a.mcap");
        let a = bare_observation(file.clone());
        let b = bare_observation(file);
        assert!(a.equal_metadata(&b));
    }

    #[test]
    fn equal_metadata_size_differs() {
        let file = File::new("/none/a.mcap");
        let a = bare_observation(file.clone());
        let mut b = bare_observation(file);
        b.size += 1;
        assert!(!a.equal_metadata(&b));
    }

    #[test]
    fn equal_metadata_mtime_differs() {
        let file = File::new("/none/a.mcap");
        let a = bare_observation(file.clone());
        let mut b = bare_observation(file);
        b.mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1);
        assert!(!a.equal_metadata(&b));
    }
}

mod candidate {
    use super::*;

    #[test]
    fn holds_single_observation() {
        let file = File::new("/none/x.mcap");
        let obs = bare_observation(file.clone());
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
            .insert(file.clone(), bare_observation(file.clone()));
        state.candidates.insert(
            file.clone(),
            Candidate {
                file: file.clone(),
                first_obs: bare_observation(file.clone()),
            },
        );
        state
            .ledger
            .insert(file.clone(), vec![stable_file(file, ts(1000))]);
        state
    }
}
