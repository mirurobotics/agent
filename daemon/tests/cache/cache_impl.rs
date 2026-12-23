// internal crates
use crate::cache::harnesses::PRUNE_CAPACITY;
use crate::test_utils::filesys::dirs::TempDir;
use miru_daemon::cache::{cache_impl::CacheImpl, CacheEntry, CacheErr};
use miru_daemon::filesys::Overwrite;

// external crates
use chrono::Utc;

#[macro_export]
macro_rules! cache_impl_tests {
    ($spawn_cache:expr, $spawn_cache_with_capacity:expr) => {
        $crate::cache::harnesses::cache_suite_tests! {
            cache_impl, $spawn_cache, $spawn_cache_with_capacity
        }
    };
}

pub mod size;

pub mod entry_map;

pub mod value_map;

pub mod entries;

pub mod values;

pub mod read_entry_optional;

pub mod read_entry;

pub mod read_optional;

pub mod read;

pub mod write;

pub mod write_if_absent;

pub mod delete;

pub mod prune;

pub mod find_entries_where;

pub mod find_where;

pub mod find_one_entry_optional;

pub mod find_one_optional;

pub mod find_one_entry;

pub mod find_one;

pub mod get_dirty_entries;
