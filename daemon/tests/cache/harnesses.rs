pub const PRUNE_CAPACITY: usize = 10;

macro_rules! cache_suite_emit {
    (
        $suite:ident,
        $(
            $group:ident {
                $($test:ident => $case:ident($spawned_cache:expr)),+ $(,)?
            }
        ),+ $(,)?
    ) => {
        $(
            pub mod $group {
                use super::*;

                $(
                    #[tokio::test]
                    async fn $test() {
                        $crate::cache::$suite::$group::$case($spawned_cache.await).await;
                    }
                )+
            }
        )+
    };
}
pub(crate) use cache_suite_emit;
