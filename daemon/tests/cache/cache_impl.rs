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

#[path = "cache_impl_size.rs"]
pub mod size;

#[path = "cache_impl_entry_map.rs"]
pub mod entry_map;

#[path = "cache_impl_value_map.rs"]
pub mod value_map;

#[path = "cache_impl_entries.rs"]
pub mod entries;

#[path = "cache_impl_values.rs"]
pub mod values;

#[path = "cache_impl_read_entry_optional.rs"]
pub mod read_entry_optional;

#[path = "cache_impl_read_entry.rs"]
pub mod read_entry;

#[path = "cache_impl_read_optional.rs"]
pub mod read_optional;

#[path = "cache_impl_read.rs"]
pub mod read;

#[path = "cache_impl_write.rs"]
pub mod write;

#[path = "cache_impl_write_if_absent.rs"]
pub mod write_if_absent;

#[path = "cache_impl_delete.rs"]
pub mod delete;

#[path = "cache_impl_prune.rs"]
pub mod prune;

#[path = "cache_impl_find_entries_where.rs"]
pub mod find_entries_where;

#[path = "cache_impl_find_where.rs"]
pub mod find_where;

#[path = "cache_impl_find_one_entry_optional.rs"]
pub mod find_one_entry_optional;

#[path = "cache_impl_find_one_optional.rs"]
pub mod find_one_optional;

#[path = "cache_impl_find_one_entry.rs"]
pub mod find_one_entry;

#[path = "cache_impl_find_one.rs"]
pub mod find_one;

#[path = "cache_impl_get_dirty_entries.rs"]
pub mod get_dirty_entries;
