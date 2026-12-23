// internal crates
use super::*;

pub async fn shutdown_impl<ImplT>((_tmp, cache, worker_handle): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    cache.shutdown().await.unwrap();
    worker_handle.await.unwrap();
}
