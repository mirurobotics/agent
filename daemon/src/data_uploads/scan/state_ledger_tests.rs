// internal crates
use crate::data_uploads::scan::state::tests::*;

mod prune_ledger {
    use super::*;

    // Below the threshold nothing is pruned, even against an empty glob
    // set (the maximally aggressive input): the audit-history guarantee.
    #[test]
    fn below_threshold_prunes_nothing() {
        let mut state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));
        seed_n(&mut state, 2);

        state.prune_ledger(&[], 3);
        assert_eq!(state.ledger_count(), 2);
    }

    // Exactly at the threshold the gate opens (pins the >= boundary):
    // glob-set members keep their full Vec history, everything else drops.
    #[test]
    fn at_threshold_drops_unglobbed_keeps_globbed() {
        let mut state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));
        let seeded = seed_n(&mut state, 4);
        let kept = &seeded[..3];
        state
            .ledger
            .get_mut(&kept[0])
            .unwrap()
            .push(stable_file(kept[0].clone(), ts(2000)));

        state.prune_ledger(kept, 4);
        assert_eq!(state.ledger_count(), 3);
        for file in kept {
            assert!(state.ledger.contains_key(file));
        }
        assert_eq!(
            state.ledger.get(&kept[0]).unwrap().len(),
            2,
            "a kept file's whole history should survive"
        );
        assert!(!state.ledger.contains_key(&seeded[3]));
    }

    // Pruning an empty ledger is a no-op (the gate returns early).
    #[test]
    fn empty_ledger_noop() {
        let mut state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));
        state.prune_ledger(&[], 1);
        assert_eq!(state.ledger_count(), 0);
    }

    fn seed_n(state: &mut RuleState, count: usize) -> Vec<File> {
        let mut files = Vec::with_capacity(count);
        for i in 0..count {
            let file = File::new(format!("/none/{i}.mcap"));
            state
                .ledger
                .insert(file.clone(), vec![stable_file(file.clone(), ts(1000))]);
            files.push(file);
        }
        files
    }
}

mod is_latest_ledger_entry {
    use super::*;

    // external crates
    use std::time::Duration;

    #[test]
    fn matches() {
        let file = File::new("/none/l.mcap");
        let mut state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));
        let mut entry = stable_file(file.clone(), ts(900));
        entry.mtime = DateTime::<Utc>::from(SystemTime::UNIX_EPOCH);
        state.ledger.insert(file.clone(), vec![entry]);
        assert!(state.is_latest_ledger_entry(&obs(file)));
    }

    #[test]
    fn metadata_differs() {
        let file = File::new("/none/l.mcap");
        let mut state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));
        let mut entry = stable_file(file.clone(), ts(900));
        entry.mtime = DateTime::<Utc>::from(SystemTime::UNIX_EPOCH);
        state.ledger.insert(file.clone(), vec![entry]);

        let mut size_changed = obs(file.clone());
        size_changed.size += 1;
        assert!(!state.is_latest_ledger_entry(&size_changed));

        let mut mtime_changed = obs(file);
        mtime_changed.mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1);
        assert!(!state.is_latest_ledger_entry(&mtime_changed));
    }

    #[test]
    fn absent() {
        let file = File::new("/none/l.mcap");
        let state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));
        assert!(!state.is_latest_ledger_entry(&obs(file)));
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

mod latest_ledger_entry_mut {
    use super::*;

    #[test]
    fn appends_alias() {
        let file = File::new("/none/l.mcap");
        let mut state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));
        state
            .ledger
            .insert(file.clone(), vec![stable_file(file.clone(), ts(900))]);

        state
            .latest_ledger_entry_mut(&file)
            .unwrap()
            .push_mtime_alias(ts(1234));
        let latest = state.ledger.get(&file).unwrap().last().unwrap();
        assert_eq!(latest.mtime_aliases, vec![ts(1234)]);
    }

    #[test]
    fn none_when_absent() {
        let file = File::new("/none/l.mcap");
        let mut state = RuleState::new(config("d", "r1", "/none/*.mcap", 0));
        assert!(state.latest_ledger_entry_mut(&file).is_none());
    }
}

mod push_mtime_alias {
    use super::*;

    #[test]
    fn dedups_against_primary_mtime() {
        let file = File::new("/none/l.mcap");
        let mut entry = stable_file(file, ts(900));
        entry.mtime = ts(500);
        entry.push_mtime_alias(ts(500));
        assert!(entry.mtime_aliases.is_empty());
    }

    #[test]
    fn dedups_repeated_alias() {
        let file = File::new("/none/l.mcap");
        let mut entry = stable_file(file, ts(900));
        entry.push_mtime_alias(ts(1234));
        entry.push_mtime_alias(ts(1234));
        entry.push_mtime_alias(ts(5678));
        entry.push_mtime_alias(ts(1234));
        assert_eq!(entry.mtime_aliases, vec![ts(1234), ts(5678)]);
    }
}

mod stable_file {
    use super::*;

    use std::time::Duration;

    #[test]
    fn matches_primary_mtime() {
        let file = File::new("/none/s.mcap");
        let mut entry = stable_file(file.clone(), ts(900));
        entry.mtime = DateTime::<Utc>::from(SystemTime::UNIX_EPOCH);
        let observation = obs(file);
        assert!(entry.has_mtime(&observation));
        assert!(entry.equal_metadata(&observation));
    }

    #[test]
    fn matches_aliased_mtime() {
        let file = File::new("/none/s.mcap");
        let aliased = SystemTime::UNIX_EPOCH + Duration::from_secs(7);
        let mut entry = stable_file(file.clone(), ts(900));
        entry.mtime = ts(0);
        entry.mtime_aliases = vec![DateTime::<Utc>::from(aliased)];
        let mut observation = obs(file);
        observation.mtime = aliased;
        assert!(entry.has_mtime(&observation));
        assert!(entry.equal_metadata(&observation));
    }

    #[test]
    fn size_mismatch() {
        let file = File::new("/none/s.mcap");
        let mut entry = stable_file(file.clone(), ts(900));
        entry.mtime = DateTime::<Utc>::from(SystemTime::UNIX_EPOCH);
        let mut observation = obs(file);
        observation.size += 1;
        assert!(!entry.equal_metadata(&observation));
    }

    #[test]
    fn mtime_mismatch() {
        let file = File::new("/none/s.mcap");
        let mut entry = stable_file(file.clone(), ts(900));
        entry.mtime = ts(0);
        let mut observation = obs(file);
        observation.mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1);
        assert!(!entry.has_mtime(&observation));
        assert!(!entry.equal_metadata(&observation));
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
