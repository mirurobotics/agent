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

pub mod find_one_entry_optional {
    use super::*;

    pub async fn find_one_entry_optional<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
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

        let after_write = Utc::now();

        let found = cache
            .find_one_entry_optional("key10", |entry| entry.key == "key10")
            .await
            .unwrap();
        assert!(found.is_none());

        let found = cache
            .find_one_entry_optional("key5", |entry| entry.key == "key5")
            .await
            .unwrap();
        assert!(found.is_some());
        assert_eq!(found.clone().unwrap().key, "key5");

        assert!(found.unwrap().last_accessed > after_write);

        let err = cache
            .find_one_entry_optional("not key5", |entry| entry.key != "key5")
            .await
            .unwrap_err();
        assert!(matches!(err, CacheErr::FoundTooManyCacheElements { .. }));
    }
}

pub mod find_one_optional {
    use super::*;

    pub async fn find_one_optional<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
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

        let after_write = Utc::now();

        let found = cache
            .find_one_optional("value10", |value| value == "value10")
            .await
            .unwrap();
        assert!(found.is_none());

        let found = cache
            .find_one_optional("value5", |value| value == "value5")
            .await
            .unwrap();
        assert!(found.is_some());
        assert_eq!(found.unwrap(), "value5");

        let entries = cache.entries().await.unwrap();
        let entry = entries.iter().find(|item| item.value == "value5").unwrap();
        assert!(entry.last_accessed > after_write);

        let err = cache
            .find_one_optional("not value5", |value| value != "value5")
            .await
            .unwrap_err();
        assert!(matches!(err, CacheErr::FoundTooManyCacheElements(_)));
    }
}

pub mod find_one_entry {
    use super::*;

    pub async fn find_one_entry<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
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

        let after_write = Utc::now();

        let error = cache
            .find_one_entry("key10", |entry| entry.key == "key10")
            .await
            .unwrap_err();
        assert!(matches!(error, CacheErr::CacheElementNotFound { .. }));

        let found = cache
            .find_one_entry("key5", |entry| entry.key == "key5")
            .await
            .unwrap();
        assert_eq!(found.key, "key5");

        assert!(found.last_accessed > after_write);

        let err = cache
            .find_one_entry("not key5", |entry| entry.key != "key5")
            .await
            .unwrap_err();
        assert!(matches!(err, CacheErr::FoundTooManyCacheElements { .. }));
    }
}

pub mod find_one {
    use super::*;

    pub async fn find_one<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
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

        let after_write = Utc::now();

        let error = cache
            .find_one("value10", |value| value == "value10")
            .await
            .unwrap_err();
        assert!(matches!(error, CacheErr::CacheElementNotFound(_)));

        let found = cache
            .find_one("value5", |value| value == "value5")
            .await
            .unwrap();
        assert_eq!(found, "value5");

        let entries = cache.entries().await.unwrap();
        let entry = entries.iter().find(|item| item.value == "value5").unwrap();
        assert!(entry.last_accessed > after_write);

        let err = cache
            .find_one("not value5", |value| value != "value5")
            .await
            .unwrap_err();
        assert!(matches!(err, CacheErr::FoundTooManyCacheElements(_)));
    }
}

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
