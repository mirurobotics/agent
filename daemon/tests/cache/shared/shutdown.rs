// internal crates
use super::*;

pub async fn shutdown_impl<F, Fut, ImplT>(spawn_cache: F)
where
    F: Fn() -> Fut + Clone,
    Fut: Future<Output = SpawnedCache<ImplT>>,
    ImplT: CacheImpl<String, String>,
{
    let (_tmp, cache, worker_handle) = spawn_cache().await;
    cache.shutdown().await.unwrap();
    worker_handle.await.unwrap();
}
