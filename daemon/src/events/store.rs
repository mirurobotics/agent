// internal crates
use crate::events::{
    errors::{CursorExpiredErr, EventsErr},
    model::{Event, EventArgs},
};
use crate::filesys::{self, files, AppendOptions, Overwrite, PathExt, WriteOptions};
use crate::trace;

// external crates
use tracing::{error, warn};

pub const DEFAULT_MAX_RETAINED: usize = 2_000;

struct LoadedLog {
    events: Vec<Event>,
    next_event_id: i64,
    ends_mid_line: bool,
}

pub struct EventStore {
    log_file: filesys::File,
    events: Vec<Event>,
    next_event_id: i64,
    ends_mid_line: bool,
    max_retained: usize,
}

impl EventStore {
    /// Skips malformed lines, so the store comes up even after a partial write or crash.
    pub async fn init(log_file: filesys::File, max_retained: usize) -> Result<Self, EventsErr> {
        let log = if log_file.exists() {
            Self::load_log(&log_file).await?
        } else {
            LoadedLog {
                events: Vec::new(),
                next_event_id: 1,
                ends_mid_line: false,
            }
        };

        Ok(Self {
            log_file,
            events: log.events,
            next_event_id: log.next_event_id,
            ends_mid_line: log.ends_mid_line,
            max_retained,
        })
    }

    pub async fn append(&mut self, event_args: EventArgs) -> Result<Event, EventsErr> {
        let event = Event::new(self.next_event_id, event_args);
        self.next_event_id = self
            .next_event_id
            .checked_add(1)
            .expect("event ID overflow: exhausted i64 space");

        let json = serde_json::to_string(&event)?;
        let line_start = if self.ends_mid_line { "\n" } else { "" };
        let appended = files::append_bytes(
            &self.log_file,
            format!("{line_start}{json}\n").as_bytes(),
            AppendOptions::SYNC,
        )
        .await;
        self.ends_mid_line = appended.is_err();
        appended?;

        self.events.push(event.clone());

        if self.needs_compaction() {
            self.try_compact().await;
        }

        Ok(event)
    }

    /// Errors if the cursor was compacted away; ids may be sparse, so it can't index by cursor.
    pub fn replay_after(&self, cursor: i64) -> Result<Vec<Event>, EventsErr> {
        if cursor != 0 {
            if let Some(earliest) = self.earliest_id().filter(|&earliest| cursor < earliest) {
                return Err(EventsErr::CursorExpiredErr(CursorExpiredErr {
                    earliest_available: earliest,
                    requested: cursor,
                    trace: trace!(),
                }));
            }
        }
        let start = self.events.partition_point(|event| event.id <= cursor);
        Ok(self.events[start..].to_vec())
    }

    pub fn earliest_id(&self) -> Option<i64> {
        self.events.first().map(|event| event.id)
    }

    pub fn latest_id(&self) -> Option<i64> {
        self.events.last().map(|event| event.id)
    }

    /// Uses `>` so the store briefly holds `max_retained + 1` events before compacting to 80%.
    pub fn needs_compaction(&self) -> bool {
        self.events.len() > self.max_retained
    }

    async fn try_compact(&mut self) {
        if let Err(err) = self.compact().await {
            error!("event store compaction failed: {err}");
        }
    }

    // Memory is trimmed only after the disk write, so a failed compaction never loses events.
    async fn compact(&mut self) -> Result<(), EventsErr> {
        let keep_count = (self.max_retained * 80) / 100;
        if self.events.len() <= keep_count {
            return Ok(());
        }
        let drain_count = self.events.len() - keep_count;

        let content = self.get_compacted_content(drain_count)?;
        self.write_compacted_content(&content).await?;

        self.events.drain(..drain_count);
        Ok(())
    }

    fn get_compacted_content(&self, drain_count: usize) -> Result<String, EventsErr> {
        let mut buf = String::new();
        for event in &self.events[drain_count..] {
            let json = serde_json::to_string(event)?;
            buf.push_str(&json);
            buf.push('\n');
        }
        Ok(buf)
    }

    async fn write_compacted_content(&self, content: &str) -> Result<(), EventsErr> {
        let tmp_file_path = self.log_file.path().with_extension("jsonl.tmp");
        let tmp_file = filesys::File::new(tmp_file_path);
        files::write_string(&tmp_file, content, WriteOptions::OVERWRITE_ATOMIC).await?;
        files::move_to(&tmp_file, &self.log_file, Overwrite::Allow).await?;
        Ok(())
    }

    async fn load_log(log_file: &filesys::File) -> Result<LoadedLog, EventsErr> {
        let mut events = Vec::new();
        let mut next_event_id: i64 = 1;

        let content = files::read_string(log_file).await?;
        for (line_num, line) in content.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let event = match serde_json::from_str::<Event>(line) {
                Ok(event) => event,
                Err(err) => {
                    warn!("skipping malformed event at line {}: {err}", line_num + 1);
                    continue;
                }
            };
            if event.id >= next_event_id {
                next_event_id = event
                    .id
                    .checked_add(1)
                    .expect("event ID overflow: exhausted i64 space");
            }
            events.push(event);
        }
        Ok(LoadedLog {
            events,
            next_event_id,
            ends_mid_line: !content.is_empty() && !content.ends_with('\n'),
        })
    }
}
