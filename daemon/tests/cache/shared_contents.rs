// internal crates
use super::*;

pub async fn size<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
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

pub async fn entries<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let result = cache.entries().await.unwrap();
    assert_eq!(result.len(), 0);

    let key1 = "key1".to_string();
    let value1 = "value1".to_string();
    cache
        .write(key1.clone(), value1.clone(), |_, _| true, Overwrite::Deny)
        .await
        .unwrap();
    let key2 = "key2".to_string();
    let value2 = "value2".to_string();
    cache
        .write(key2.clone(), value2.clone(), |_, _| true, Overwrite::Deny)
        .await
        .unwrap();

    let mut result = cache.entries().await.unwrap();
    result.sort();
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].key, key1);
    assert_eq!(result[0].value, value1);
    assert_eq!(result[1].key, key2);
    assert_eq!(result[1].value, value2);
}

pub async fn values<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let result = cache.values().await.unwrap();
    assert_eq!(result.len(), 0);

    let key1 = "key1".to_string();
    let value1 = "value1".to_string();
    cache
        .write(key1.clone(), value1.clone(), |_, _| true, Overwrite::Deny)
        .await
        .unwrap();
    let key2 = "key2".to_string();
    let value2 = "value2".to_string();
    cache
        .write(key2.clone(), value2.clone(), |_, _| true, Overwrite::Deny)
        .await
        .unwrap();

    let mut result = cache.values().await.unwrap();
    result.sort();
    assert_eq!(result.len(), 2);
    assert_eq!(result[0], value1);
    assert_eq!(result[1], value2);
}

pub async fn entry_map<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let result = cache.entry_map().await.unwrap();
    assert_eq!(result.len(), 0);

    let key1 = "key1".to_string();
    let value1 = "value1".to_string();
    cache
        .write(key1.clone(), value1.clone(), |_, _| true, Overwrite::Deny)
        .await
        .unwrap();
    let key2 = "key2".to_string();
    let value2 = "value2".to_string();
    cache
        .write(key2.clone(), value2.clone(), |_, _| true, Overwrite::Deny)
        .await
        .unwrap();

    let result = cache.entry_map().await.unwrap();
    assert_eq!(result.len(), 2);
    assert_eq!(
        result.get(&key1).map(|entry| entry.value.clone()),
        Some(value1.clone())
    );
    assert_eq!(
        result.get(&key2).map(|entry| entry.value.clone()),
        Some(value2.clone())
    );
}

pub async fn value_map<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let result = cache.value_map().await.unwrap();
    assert_eq!(result.len(), 0);

    let key1 = "key1".to_string();
    let value1 = "value1".to_string();
    cache
        .write(key1.clone(), value1.clone(), |_, _| true, Overwrite::Deny)
        .await
        .unwrap();
    let key2 = "key2".to_string();
    let value2 = "value2".to_string();
    cache
        .write(key2.clone(), value2.clone(), |_, _| true, Overwrite::Deny)
        .await
        .unwrap();

    let result = cache.value_map().await.unwrap();
    assert_eq!(result.len(), 2);
    assert_eq!(result.get(&key1), Some(&value1));
    assert_eq!(result.get(&key2), Some(&value2));
}

pub async fn get_dirty_entries<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    for i in 0..10 {
        let key = format!("key{i}");
        let value = format!("value{i}");
        cache
            .write(key, value, |_, _| true, Overwrite::Deny)
            .await
            .unwrap();
    }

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
