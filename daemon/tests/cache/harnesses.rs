pub const PRUNE_CAPACITY: usize = 10;

macro_rules! cache_suite_tests {
    ($suite:ident, $spawn_cache:expr, $spawn_cache_with_capacity:expr) => {
        $crate::cache::harnesses::cache_suite_emit! {
            suite, $spawn_cache, $spawn_cache_with_capacity,
            prune {
                small: [
                    empty_cache,
                    cache_equal_to_max_size,
                    remove_oldest_entries,
                ],
            },
        }
        $crate::cache::harnesses::cache_suite_emit! {
            $suite, $spawn_cache, $spawn_cache_with_capacity,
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
            get_dirty_entries {
                default: [get_dirty_entries],
            },
        }
    };
}
pub(crate) use cache_suite_tests;

macro_rules! cache_suite_emit {
    (
        $suite:ident, $spawn_cache:expr, $spawn_cache_with_capacity:expr,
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
                        $crate::cache::$suite::$group::$default($spawn_cache().await).await;
                    }
                )+)?
                $($(
                    #[tokio::test]
                    async fn $small() {
                        $crate::cache::$suite::$group::$small(
                            $spawn_cache_with_capacity($crate::cache::harnesses::PRUNE_CAPACITY)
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
