// standard crates
use std::ops::Range;

// internal crates
use crate::test_utils::filesys::dirs::TempDir;
use miru_daemon::cache::{cache_impl::CacheImpl, shared::Cache, CacheEntry, CacheErr};
use miru_daemon::filesys::Overwrite;

// external crates
use chrono::Utc;
use tokio::task::JoinHandle;

pub const PRUNE_CAPACITY: usize = 10;

type SpawnedCache<ImplT> = (TempDir, Cache<ImplT, String, String>, JoinHandle<()>);

#[macro_export]
macro_rules! shared_cache_tests {
    ($spawn_cache:expr, $spawn_cache_with_capacity:expr) => {
        $crate::cache::shared::cache_suite_emit! {
            $spawn_cache, $spawn_cache_with_capacity,
            shutdown {
                default: [shutdown],
            },
            size {
                default: [size],
            },
            entry_map {
                default: [entry_map],
            },
            value_map {
                default: [value_map],
            },
            entries {
                default: [entries],
            },
            values {
                default: [values],
            },
            read_entry_optional {
                default: [doesnt_exist, exists],
            },
            read_entry {
                default: [doesnt_exist, exists],
            },
            read_optional {
                default: [doesnt_exist, exists],
            },
            read {
                default: [doesnt_exist, exists],
            },
            write {
                default: [
                    absent_overwrite_false,
                    absent_overwrite_true,
                    exists_overwrite_false,
                    exists_overwrite_true,
                ],
                small: [trigger_prune],
            },
            write_if_absent {
                default: [inserts_when_absent, noop_when_present],
            },
            delete {
                default: [doesnt_exist, exists],
            },
            prune {
                small: [
                    empty_cache,
                    cache_equal_to_max_size,
                    remove_oldest_entries,
                ],
            },
            get_dirty_entries {
                default: [get_dirty_entries],
            },
            find_entries_where {
                default: [find_entries_where],
            },
            find_where {
                default: [find_where],
            },
            find_one_entry_optional {
                default: [find_one_entry_optional],
            },
            find_one_optional {
                default: [find_one_optional],
            },
            find_one_entry {
                default: [find_one_entry],
            },
            find_one {
                default: [find_one],
            },
        }
    };
}

macro_rules! cache_suite_emit {
    (
        $spawn_cache:expr, $spawn_cache_with_capacity:expr,
        $(
            $group:ident {
                $(default: [$($default:ident),+ $(,)?] $(,)?)?
                $(small: [$($small:ident),+ $(,)?] $(,)?)?
            }
        ),* $(,)?
    ) => {
        $(
            pub mod $group {
                use super::*;

                $($(
                    #[tokio::test]
                    async fn $default() {
                        $crate::cache::shared::$group::$default($spawn_cache().await).await;
                    }
                )+)?
                $($(
                    #[tokio::test]
                    async fn $small() {
                        $crate::cache::shared::$group::$small(
                            $spawn_cache_with_capacity($crate::cache::shared::PRUNE_CAPACITY)
                                .await,
                        )
                        .await;
                    }
                )+)?
            }
        )*
    };
}
pub(crate) use cache_suite_emit;

#[path = "shared_shutdown.rs"]
pub mod shutdown;

#[path = "shared_size.rs"]
pub mod size;

#[path = "shared_entry_map.rs"]
pub mod entry_map;

#[path = "shared_value_map.rs"]
pub mod value_map;

#[path = "shared_entries.rs"]
pub mod entries;

#[path = "shared_values.rs"]
pub mod values;

#[path = "shared_read_entry_optional.rs"]
pub mod read_entry_optional;

#[path = "shared_read_entry.rs"]
pub mod read_entry;

#[path = "shared_read_optional.rs"]
pub mod read_optional;

#[path = "shared_read.rs"]
pub mod read;

#[path = "shared_write.rs"]
pub mod write;

#[path = "shared_write_if_absent.rs"]
pub mod write_if_absent;

#[path = "shared_delete.rs"]
pub mod delete;

#[path = "shared_prune.rs"]
pub mod prune;

#[path = "shared_find_entries_where.rs"]
pub mod find_entries_where;

#[path = "shared_find_where.rs"]
pub mod find_where;

#[path = "shared_find_one_entry_optional.rs"]
pub mod find_one_entry_optional;

#[path = "shared_find_one_optional.rs"]
pub mod find_one_optional;

#[path = "shared_find_one_entry.rs"]
pub mod find_one_entry;

#[path = "shared_find_one.rs"]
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
