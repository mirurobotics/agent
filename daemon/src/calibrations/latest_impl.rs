// standard crates
use std::cmp::Reverse;
use std::collections::HashSet;

// internal crates
use crate::calibrations::{
    errors::{CalibrationNotFoundErr, CalibrationStoreFullErr, CalibrationsErr},
    report::{Report, ReportMetadata},
};
use crate::disk::layout::LatestCalsLayout;
use crate::filesys::{dirs, files, Dir, File, FileSysErr, WriteOptions};
use crate::trace;

// external crates
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tracing::{error, warn};
use uuid::Uuid;

type Index = Vec<ReportMetadata>;

// An object, as `queue.json` is, so a field for the whole store can be added.
#[derive(Default, Deserialize, Serialize)]
struct IndexFile {
    entries: Index,
}

/// An empty list means any; `None` in `role` or `aspect` matches an entry reported without one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub legacy_component: Vec<String>,
    pub role: Vec<Option<String>>,
    pub aspect: Vec<Option<String>>,
    /// Matches the entry's key.
    pub component: Vec<String>,
}

impl Filter {
    pub fn is_match(&self, metadata: &ReportMetadata) -> bool {
        matches(&self.legacy_component, &metadata.component)
            && matches(&self.role, &metadata.role)
            && matches(&self.aspect, &metadata.aspect)
            && matches(&self.component, &metadata.key())
    }
}

pub(crate) struct LatestStoreImpl {
    index: File,
    contents: Dir,
    capacity: usize,
}

impl LatestStoreImpl {
    pub(crate) fn new(layout: LatestCalsLayout, capacity: usize) -> Self {
        Self {
            index: layout.index(),
            contents: layout.contents(),
            capacity,
        }
    }

    pub(crate) async fn put(
        &self,
        metadata: ReportMetadata,
        data: &str,
    ) -> Result<(), CalibrationsErr> {
        let index = self.read_index().await?;
        self.put_impl(index, metadata, data).await
    }

    pub(crate) async fn put_if_newer(
        &self,
        metadata: ReportMetadata,
        data: &str,
    ) -> Result<bool, CalibrationsErr> {
        let index = self.read_index().await?;
        if index.iter().any(|entry| entry.is_as_new_as(&metadata)) {
            return Ok(false);
        }
        self.put_impl(index, metadata, data).await?;
        Ok(true)
    }

    async fn put_impl(
        &self,
        mut index: Index,
        metadata: ReportMetadata,
        data: &str,
    ) -> Result<(), CalibrationsErr> {
        let replaced = take_entry(&mut index, &metadata);
        if replaced.is_none() {
            check_capacity(index.len(), self.capacity)?;
        }
        let report_id = metadata.report_id;
        self.write_content(report_id, data).await?;
        index.push(metadata);
        self.write_index(index).await?;
        if let Some(replaced) = replaced.filter(|entry| entry.report_id != report_id) {
            self.delete_content(replaced.report_id).await;
        }
        Ok(())
    }

    pub(crate) async fn list(
        &self,
        filter: &Filter,
    ) -> Result<Vec<ReportMetadata>, CalibrationsErr> {
        let mut entries = self.read_index().await?;
        entries.retain(|metadata| filter.is_match(metadata));
        entries.sort_by_cached_key(ReportMetadata::key);
        Ok(entries)
    }

    pub(crate) async fn get(&self, report_id: Uuid) -> Result<Report, CalibrationsErr> {
        let index = self.read_index().await?;
        let Some(entry) = index.into_iter().find(|entry| entry.report_id == report_id) else {
            return Err(not_found(report_id));
        };
        match files::read_string(&self.content_file(report_id)).await {
            Err(FileSysErr::PathDoesNotExistErr(_)) => Err(not_found(report_id)),
            result => Ok(Report {
                metadata: entry,
                data: result?,
            }),
        }
    }

    pub(crate) async fn invalidate(
        &self,
        report_id: Uuid,
        invalidated_at: DateTime<Utc>,
    ) -> Result<ReportMetadata, CalibrationsErr> {
        let mut index = self.read_index().await?;
        let Some(entry) = index.iter_mut().find(|entry| entry.report_id == report_id) else {
            return Err(not_found(report_id));
        };
        if entry.invalidated_at.is_some() {
            return Ok(entry.clone());
        }
        entry.invalidated_at = Some(invalidated_at);
        let entry = entry.clone();
        self.write_index(index).await?;
        Ok(entry)
    }

    async fn read_index(&self) -> Result<Index, CalibrationsErr> {
        Ok(removed_duplicates(self.read_index_file().await?))
    }

    async fn write_index(&self, index: Index) -> Result<(), FileSysErr> {
        let file = IndexFile { entries: index };
        files::write_json(&self.index, &file, WriteOptions::OVERWRITE_ATOMIC).await
    }

    async fn write_content(&self, report_id: Uuid, data: &str) -> Result<(), FileSysErr> {
        let file = self.content_file(report_id);
        files::write_string(&file, data, WriteOptions::OVERWRITE_ATOMIC).await
    }

    async fn delete_content(&self, report_id: Uuid) {
        files::delete_or_warn(&self.content_file(report_id)).await;
    }

    fn content_file(&self, report_id: Uuid) -> File {
        self.contents.file(&report_id.to_string())
    }

    // Reads the index as written, so content stays while any entry names it, even one a read drops.
    pub(crate) async fn prune_orphaned_contents(&self) {
        let index = match self.read_index_file().await {
            Ok(index) => index,
            Err(err) => {
                error!("calibrations: not pruning latest contents, index unreadable: {err}");
                return;
            }
        };
        let named: HashSet<String> = index
            .iter()
            .map(|metadata| metadata.report_id.to_string())
            .collect();
        dirs::delete_files_except(&self.contents, &named).await;
    }

    async fn read_index_file(&self) -> Result<Index, CalibrationsErr> {
        match files::read_json_with_retry::<IndexFile>(&self.index).await {
            Err(FileSysErr::PathDoesNotExistErr(_)) => Ok(Index::new()),
            result => Ok(result?.entries),
        }
    }
}

fn take_entry(index: &mut Index, metadata: &ReportMetadata) -> Option<ReportMetadata> {
    let key = metadata.key();
    let slot = index.iter().position(|entry| entry.key() == key)?;
    Some(index.swap_remove(slot))
}

// An agent that keyed the store by component, role and aspect can have left duplicates.
fn removed_duplicates(mut index: Index) -> Index {
    index.sort_by_key(|entry| Reverse(entry.reported_at));
    let mut keys = HashSet::new();
    index.retain(|entry| keys.insert(entry.key()));
    index
}

fn matches<T: PartialEq>(values: &[T], value: &T) -> bool {
    values.is_empty() || values.contains(value)
}

fn check_capacity(size: usize, capacity: usize) -> Result<(), CalibrationsErr> {
    if size < capacity {
        return Ok(());
    }
    let err = CalibrationStoreFullErr {
        capacity,
        trace: trace!(),
    };
    warn!("calibrations: rejecting report: {err}");
    Err(err.into())
}

fn not_found(report_id: Uuid) -> CalibrationsErr {
    CalibrationsErr::NotFoundErr(CalibrationNotFoundErr {
        report_id: report_id.to_string(),
        trace: trace!(),
    })
}

#[cfg(test)]
#[path = "latest_impl_tests.rs"]
mod tests;
