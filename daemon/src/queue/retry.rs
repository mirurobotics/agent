// internal crates
use crate::cooldown;
use crate::errors::Error;

// external crates
use chrono::{DateTime, TimeDelta, Utc};

/// A network error waits a flat `backoff.base_secs` and doesn't count as an attempt.
#[derive(Clone, Copy, Debug)]
pub struct RetryPolicy {
    /// Total counted attempts per job before it is dropped.
    pub attempts: u32,
    /// The exponent is the job's attempt count minus one.
    pub backoff: cooldown::Backoff,
    /// Ends a job whatever the error, including one whose failures never count.
    pub max_age: TimeDelta,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            attempts: 30,
            backoff: cooldown::Backoff {
                base_secs: 10,
                growth_factor: 2,
                max_secs: 3600,
            },
            max_age: TimeDelta::days(7),
        }
    }
}

/// What to do with a job whose attempt failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Retry it in `wait_secs`, recording `attempts`.
    Retry { attempts: u32, wait_secs: i64 },
    /// Drop it: the error says it can never succeed.
    Terminal { attempts: u32 },
    /// Drop it: it has used up its attempts.
    OutOfAttempts { attempts: u32 },
    /// Drop it: it is older than `max_age`.
    TooOld { attempts: u32, age: TimeDelta },
}

impl RetryPolicy {
    /// The latest deadline a retry can be given from `now`; a later one came from a clock jump.
    pub fn horizon(&self, now: DateTime<Utc>) -> DateTime<Utc> {
        now + TimeDelta::seconds(self.backoff.max_secs.max(0))
    }

    /// A network error doesn't count as an attempt, even if it is also marked terminal.
    pub fn on_failure(&self, err: &impl Error, attempts: u32, age: TimeDelta) -> Verdict {
        if err.is_network_conn_err() {
            return self.on_uncounted_failure(attempts, age);
        }
        self.on_counted_failure(err.is_terminal(), attempts.saturating_add(1), age)
    }

    /// `attempts` stays as it is and the job waits a flat `base_secs`.
    pub fn on_uncounted_failure(&self, attempts: u32, age: TimeDelta) -> Verdict {
        if age >= self.max_age {
            return Verdict::TooOld { attempts, age };
        }
        let wait_secs = self.backoff.base_secs.max(0);
        Verdict::Retry {
            attempts,
            wait_secs,
        }
    }

    fn on_counted_failure(&self, terminal: bool, attempts: u32, age: TimeDelta) -> Verdict {
        if terminal {
            return Verdict::Terminal { attempts };
        }
        if age >= self.max_age {
            return Verdict::TooOld { attempts, age };
        }
        if attempts >= self.attempts {
            return Verdict::OutOfAttempts { attempts };
        }
        let wait_secs = cooldown::calc(&self.backoff, attempts - 1).max(0);
        Verdict::Retry {
            attempts,
            wait_secs,
        }
    }
}
