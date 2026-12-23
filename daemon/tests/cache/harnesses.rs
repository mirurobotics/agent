pub const PRUNE_CAPACITY: usize = 10;

macro_rules! cache_suite_emit {
    (
        $suite:ident, $spawn_cache:expr, $spawn_cache_with_capacity:expr,
        $(
            $group:ident {
                default: [$($default:ident),* $(,)?],
                small: [$($small:ident),* $(,)?] $(,)?
            }
        ),* $(,)?
    ) => {
        $(
            pub mod $group {
                use super::*;

                $(
                    #[tokio::test]
                    async fn $default() {
                        $crate::cache::$suite::$group::$default($spawn_cache().await).await;
                    }
                )*
                $(
                    #[tokio::test]
                    async fn $small() {
                        $crate::cache::$suite::$group::$small(
                            $spawn_cache_with_capacity($crate::cache::harnesses::PRUNE_CAPACITY)
                                .await,
                        )
                        .await;
                    }
                )*
            }
        )*
    };
}
pub(crate) use cache_suite_emit;
