// internal crates
use crate::test_utils::filesys::dirs::TempDir;
use miru_daemon::cache::{cache_impl::CacheImpl, CacheErr};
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
