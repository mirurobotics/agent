// internal crates
use super::*;

pub async fn shutdown<ImplT>(fixture: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    fixture.cache.shutdown().await.unwrap();
    fixture.worker_task.await.unwrap();
}

pub async fn contents_after_shutdown<ImplT>(fixture: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let cache = stopped(fixture).await;

    assert_stopped(cache.size().await);
    assert_stopped(cache.entries().await);
    assert_stopped(cache.values().await);
    assert_stopped(cache.entry_map().await);
    assert_stopped(cache.value_map().await);
    assert_stopped(cache.get_dirty_entries().await);
}

pub async fn lookups_after_shutdown<ImplT>(fixture: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let cache = stopped(fixture).await;
    let key = || "key".to_string();

    assert_stopped(cache.read(key()).await);
    assert_stopped(cache.read_optional(key()).await);
    assert_stopped(cache.read_entry(key()).await);
    assert_stopped(cache.read_entry_optional(key()).await);
    assert_stopped(cache.find_where(|_| true).await);
    assert_stopped(cache.find_one("any", |_| true).await);
    assert_stopped(cache.find_one_optional("any", |_| true).await);
    assert_stopped(cache.find_entries_where(|_| true).await);
    assert_stopped(cache.find_one_entry("any", |_| true).await);
    assert_stopped(cache.find_one_entry_optional("any", |_| true).await);
}

pub async fn writes_after_shutdown<ImplT>(fixture: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let cache = stopped(fixture).await;
    let key = || "key".to_string();
    let value = || "value".to_string();

    let written = cache.write(key(), value(), |_, _| true, Overwrite::Allow);
    assert_stopped(written.await);
    assert_stopped(cache.write_if_absent(key(), value(), |_, _| true).await);
    assert_stopped(cache.delete(key()).await);
    assert_stopped(cache.prune().await);
    assert_stopped(cache.shutdown().await);
}

async fn stopped<ImplT>(fixture: SpawnedCache<ImplT>) -> Cache<ImplT, String, String>
where
    ImplT: CacheImpl<String, String>,
{
    fixture.cache.shutdown().await.unwrap();
    fixture.worker_task.await.unwrap();
    fixture.cache
}

fn assert_stopped<T>(result: Result<T, CacheErr>) {
    assert!(matches!(result, Err(CacheErr::SendActorMessageErr(_))));
}
