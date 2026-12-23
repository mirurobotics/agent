pub const PRUNE_CAPACITY: usize = 10;

macro_rules! cache_suite_tests {
    ($suite:ident, $spawn_cache:expr, $spawn_cache_with_capacity:expr) => {
        $crate::cache::harnesses::cache_suite_emit! {
            $suite, $spawn_cache, $spawn_cache_with_capacity,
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
