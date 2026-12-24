// internal crates
use super::*;

pub async fn shutdown<ImplT>(fixture: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    fixture.cache.shutdown().await.unwrap();
    fixture.worker_task.await.unwrap();
}
