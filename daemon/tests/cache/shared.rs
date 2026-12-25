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

pub struct SpawnedCache<ImplT>
where
    ImplT: CacheImpl<String, String>,
{
    pub _dir: TempDir,
    pub cache: Cache<ImplT, String, String>,
    pub worker_task: JoinHandle<()>,
}

#[macro_export]
macro_rules! shared_cache_tests {
    ($spawn_cache:expr, $spawn_cache_with_capacity:expr) => {
        $crate::cache::shared::cache_suite_emit! {
            $spawn_cache, $spawn_cache_with_capacity,
            shutdown {
                default: [
                    shutdown,
                    contents_after_shutdown,
                    lookups_after_shutdown,
                    writes_after_shutdown,
                ],
            },
            contents {
                default: [
                    size,
                    entries,
                    values,
                    entry_map,
                    value_map,
                    get_dirty_entries,
                ],
            },
            read {
                default: [
                    read_missing,
                    read_exists,
                    read_optional_missing,
                    read_optional_exists,
                    read_entry_missing,
                    read_entry_exists,
                    read_entry_optional_missing,
                    read_entry_optional_exists,
                ],
            },
            write {
                default: [
                    absent_overwrite_false,
                    absent_overwrite_true,
                    exists_overwrite_false,
                    exists_overwrite_true,
                    write_if_absent_when_absent,
                    write_if_absent_when_present,
                    delete_missing,
                    delete_exists,
                ],
                small: [
                    trigger_prune,
                    prune_empty_cache,
                    prune_cache_equal_to_max_size,
                    prune_remove_oldest_entries,
                ],
            },
            find {
                default: [
                    find_where,
                    find_entries_where,
                    find_one,
                    find_one_optional,
                    find_one_entry,
                    find_one_entry_optional,
                ],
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

async fn write_entries<ImplT>(
    cache: &Cache<ImplT, String, String>,
    ids: Range<usize>,
    overwrite: Overwrite,
) where
    ImplT: CacheImpl<String, String>,
{
    for i in ids {
        let key = format!("key{i}");
        let value = format!("value{i}");
        cache
            .write(key, value, |_, _| true, overwrite)
            .await
            .unwrap();
    }
}

#[path = "shared_shutdown.rs"]
pub mod shutdown;

#[path = "shared_contents.rs"]
pub mod contents;

#[path = "shared_read.rs"]
pub mod read;

#[path = "shared_write.rs"]
pub mod write;

#[path = "shared_find.rs"]
pub mod find;
