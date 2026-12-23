// standard crates
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

// external crates
use chrono::{DateTime, Utc};

/// A clock that tests step forward independently of wall-clock time.
#[derive(Clone)]
pub struct StepClock {
    secs: Arc<AtomicI64>,
}

impl StepClock {
    pub fn new(start_secs: i64) -> Self {
        Self {
            secs: Arc::new(AtomicI64::new(start_secs)),
        }
    }

    pub fn now_fn(&self) -> impl Fn() -> DateTime<Utc> {
        let secs = self.secs.clone();
        move || DateTime::from_timestamp(secs.load(Ordering::SeqCst), 0).unwrap()
    }

    pub fn advance(&self, secs: i64) {
        self.secs.fetch_add(secs, Ordering::SeqCst);
    }
}
