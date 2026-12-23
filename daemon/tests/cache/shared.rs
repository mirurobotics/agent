// standard crates
use std::ops::Range;

// internal crates
use crate::cache::harnesses::PRUNE_CAPACITY;
use crate::test_utils::filesys::dirs::TempDir;
use miru_daemon::cache::{cache_impl::CacheImpl, shared::Cache, CacheEntry, CacheErr};
use miru_daemon::filesys::Overwrite;

// external crates
use chrono::Utc;
use tokio::task::JoinHandle;

type SpawnedCache<ImplT> = (TempDir, Cache<ImplT, String, String>, JoinHandle<()>);

#[macro_export]
macro_rules! shared_cache_tests {
    ($spawn_cache:expr, $spawn_cache_with_capacity:expr) => {
        $crate::cache::harnesses::cache_suite_emit! {
            shared, $spawn_cache, $spawn_cache_with_capacity,
            shutdown {
                default: [shutdown],
            },
        }
        $crate::cache::harnesses::cache_suite_tests! {
            shared, $spawn_cache, $spawn_cache_with_capacity
        }
    };
}

pub mod shutdown;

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

pub mod get_dirty_entries {
    use super::*;

    pub async fn get_dirty_entries<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
    where
        ImplT: CacheImpl<String, String>,
    {
        for i in 0..10 {
            let key = format!("key{i}");
            let value = format!("value{i}");
            cache
                .write(key, value, |_, _| true, Overwrite::Deny)
                .await
                .unwrap();
        }

        let dirty_entries = cache.get_dirty_entries().await.unwrap();
        assert_eq!(dirty_entries.len(), 10);

        for i in 10..20 {
            let key = format!("key{i}");
            let value = format!("value{i}");
            cache
                .write(key, value, |_, _| false, Overwrite::Deny)
                .await
                .unwrap();
        }

        let dirty_entries = cache.get_dirty_entries().await.unwrap();
        assert_eq!(dirty_entries.len(), 10);
    }
}
