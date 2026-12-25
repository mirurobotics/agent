// internal crates
use crate::data_uploads::retention::job::Job;
use crate::filesys::File;
use crate::queue::file::*;

#[tokio::test]
async fn accessors_expose_the_queued_entries_in_order() {
    let mut queue = FileQueue::<Job>::new(4);
    queue.enqueue(job("a.log")).await.unwrap();
    queue.enqueue(job("b.log")).await.unwrap();

    assert_eq!(queue.entries(), vec![job("a.log"), job("b.log")]);

    let entries = queue.queue_entries();
    let jobs: Vec<Job> = entries.iter().map(|entry| entry.job.clone()).collect();
    assert_eq!(jobs, queue.entries());
    assert_ne!(entries[0].id, entries[1].id);
}

fn job(name: &str) -> Job {
    Job {
        file: File::new(format!("/data/{name}")),
        size: 42,
        digest: format!("sha256:{name}"),
        mtime: DateTime::from_timestamp(900, 0).unwrap(),
        first_observed_at: DateTime::from_timestamp(1000, 0).unwrap(),
        last_observed_at: DateTime::from_timestamp(1000, 0).unwrap(),
        ttl_secs: 0,
        file_rule_id: "file_rule_1".to_string(),
        deployment_id: "dpl_1".to_string(),
    }
}
