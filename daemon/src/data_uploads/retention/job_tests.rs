// internal crates
use crate::data_uploads::retention::job::Job;
use crate::filesys::File;

// external crates
use chrono::{DateTime, Utc};

#[test]
fn ready_at_adds_ttl_and_saturates_on_overflow() {
    assert_eq!(
        job(1000, 300).ready_at(),
        DateTime::from_timestamp(1300, 0).unwrap()
    );

    assert_eq!(
        job(1000, u64::MAX).ready_at(),
        DateTime::<Utc>::MAX_UTC,
        "a TTL chrono can't represent should never come due"
    );
}

fn job(observed_secs: i64, ttl_secs: u64) -> Job {
    let observed_at = DateTime::from_timestamp(observed_secs, 0).unwrap();
    Job {
        file: File::new("/data/a.log"),
        size: 4,
        digest: "sha256:unused".to_string(),
        mtime: DateTime::from_timestamp(900, 0).unwrap(),
        first_observed_at: observed_at,
        last_observed_at: observed_at,
        ttl_secs,
        file_rule_id: "file_rule_1".to_string(),
        deployment_id: "dpl_1".to_string(),
    }
}
