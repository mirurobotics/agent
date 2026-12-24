// internal crates
use super::*;

pub async fn size<ImplT>(SpawnedCache { cache, .. }: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    assert_eq!(cache.size().await.unwrap(), 0);

    write_entries(&cache, 0..10, Overwrite::Deny).await;
    assert_eq!(cache.size().await.unwrap(), 10);

    write_entries(&cache, 10..20, Overwrite::Deny).await;
    assert_eq!(cache.size().await.unwrap(), 20);

    write_entries(&cache, 5..15, Overwrite::Allow).await;
    assert_eq!(cache.size().await.unwrap(), 20);
}

pub async fn entries<ImplT>(SpawnedCache { cache, .. }: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let result = cache.entries().await.unwrap();
    assert_eq!(result.len(), 0);

    write_entries(&cache, 1..3, Overwrite::Deny).await;

    let mut result = cache.entries().await.unwrap();
    result.sort();
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].key, "key1");
    assert_eq!(result[0].value, "value1");
    assert_eq!(result[1].key, "key2");
    assert_eq!(result[1].value, "value2");
}

pub async fn values<ImplT>(SpawnedCache { cache, .. }: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let result = cache.values().await.unwrap();
    assert_eq!(result.len(), 0);

    write_entries(&cache, 1..3, Overwrite::Deny).await;

    let mut result = cache.values().await.unwrap();
    result.sort();
    assert_eq!(result.len(), 2);
    assert_eq!(result[0], "value1");
    assert_eq!(result[1], "value2");
}

pub async fn entry_map<ImplT>(SpawnedCache { cache, .. }: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let result = cache.entry_map().await.unwrap();
    assert_eq!(result.len(), 0);

    write_entries(&cache, 1..3, Overwrite::Deny).await;

    let result = cache.entry_map().await.unwrap();
    assert_eq!(result.len(), 2);
    assert_eq!(result["key1"].value, "value1");
    assert_eq!(result["key2"].value, "value2");
}

pub async fn value_map<ImplT>(SpawnedCache { cache, .. }: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let result = cache.value_map().await.unwrap();
    assert_eq!(result.len(), 0);

    write_entries(&cache, 1..3, Overwrite::Deny).await;

    let result = cache.value_map().await.unwrap();
    assert_eq!(result.len(), 2);
    assert_eq!(result["key1"], "value1");
    assert_eq!(result["key2"], "value2");
}

pub async fn get_dirty_entries<ImplT>(SpawnedCache { cache, .. }: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    write_entries(&cache, 0..10, Overwrite::Deny).await;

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
