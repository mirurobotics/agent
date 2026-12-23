// internal crates
use crate::data_uploads::scan::state::tests::*;

mod accessors {
    use super::*;

    #[test]
    fn new_starts_empty() {
        let state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));

        assert_eq!(state.rule().id, "r1");
        assert!(state.preexisting.is_empty());
        assert!(state.candidates.is_empty());
        assert!(state.ledger.is_empty());
        assert_eq!(state.ledger_count(), 0);
        assert!(!state.has_candidates());
    }

    #[test]
    fn rule() {
        let mut cfg = config("d", "r1", "/logs/*.mcap", 60);
        cfg.rule.id = "rule-42".to_string();
        let state = RuleState::new(cfg);

        assert_eq!(state.rule().id, "rule-42");
        assert_eq!(state.rule().source.glob, "/logs/*.mcap");
    }

    #[test]
    fn ledger_count() {
        let mut state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));
        assert_eq!(state.ledger_count(), 0);

        let file = File::new("/none/a.mcap");
        state
            .ledger
            .insert(file.clone(), vec![stable_file(file, ts(1000))]);
        assert_eq!(state.ledger_count(), 1);
    }

    #[test]
    fn has_candidates() {
        let mut state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));
        assert!(!state.has_candidates());

        let file = File::new("/none/c.mcap");
        state.candidates.insert(
            file.clone(),
            Candidate {
                file: file.clone(),
                first_obs: observation(file.clone()),
            },
        );
        assert!(state.has_candidates());
    }

    #[test]
    fn is_candidate() {
        let file = File::new("/none/c.mcap");
        let mut state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));

        assert!(!state.is_candidate(&file));

        state.candidates.insert(
            file.clone(),
            Candidate {
                file: file.clone(),
                first_obs: observation(file.clone()),
            },
        );
        assert!(state.is_candidate(&file));
    }
}

mod is_preexisting {
    use super::*;

    // external crates
    use std::time::Duration;

    #[test]
    fn does_not_exist() {
        let state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));
        let obs = observation(File::new("/none/p.mcap"));
        assert!(!state.is_preexisting(&obs));
    }

    #[test]
    fn metadata_not_equal() {
        let file = File::new("/none/p.mcap");
        let mut state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));
        state
            .preexisting
            .insert(file.clone(), observation(file.clone()));

        let mut size_changed = observation(file.clone());
        size_changed.size += 1;
        assert!(!state.is_preexisting(&size_changed));

        let mut mtime_changed = observation(file);
        mtime_changed.mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1);
        assert!(!state.is_preexisting(&mtime_changed));
    }

    #[test]
    fn is_preexisting() {
        let file = File::new("/none/p.mcap");
        let mut state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));
        let obs = observation(file.clone());
        state.preexisting.insert(file, obs.clone());
        assert!(state.is_preexisting(&obs));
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
