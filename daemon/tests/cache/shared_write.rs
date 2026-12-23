// internal crates
use super::*;

pub async fn absent_overwrite_false<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let before_write = Utc::now();
    let key = "1234567890".to_string();
    let value = "value".to_string();
    cache
        .write(key.clone(), value.clone(), |_, _| false, Overwrite::Deny)
        .await
        .unwrap();

    let entries = cache.entry_map().await.unwrap();
    let read_entry = entries.get(&key).unwrap();
    assert_eq!(read_entry.value, value);

    assert!(!read_entry.is_dirty);

    assert!(read_entry.created_at > before_write);
    assert_eq!(read_entry.last_accessed, read_entry.created_at);
}

pub async fn absent_overwrite_true<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let key = "1234567890".to_string();
    let value = "value".to_string();
    let before_write = Utc::now();
    cache
        .write(key.clone(), value.clone(), |_, _| true, Overwrite::Allow)
        .await
        .unwrap();

    let entries = cache.entry_map().await.unwrap();
    let read_entry = entries.get(&key).unwrap();
    assert_eq!(read_entry.value, value);

    assert!(read_entry.is_dirty);

    assert!(read_entry.created_at > before_write);
    assert_eq!(read_entry.last_accessed, read_entry.created_at);
}

pub async fn exists_overwrite_false<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let key = "1234567890".to_string();
    let value = "value".to_string();
    cache
        .write(key.clone(), value.clone(), |_, _| true, Overwrite::Deny)
        .await
        .unwrap();

    assert!(matches!(
        cache
            .write(key.clone(), value.clone(), |_, _| true, Overwrite::Deny)
            .await
            .unwrap_err(),
        CacheErr::CannotOverwriteCacheElement { .. }
    ));
}

pub async fn exists_overwrite_true<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let key = "1234567890".to_string();
    let value = "value".to_string();
    let before_creation = Utc::now();
    cache
        .write(key.clone(), value.clone(), |_, _| true, Overwrite::Deny)
        .await
        .unwrap();

    cache
        .write(key.clone(), value.clone(), |_, _| false, Overwrite::Allow)
        .await
        .unwrap();

    let entries = cache.entry_map().await.unwrap();
    let read_entry = entries.get(&key).unwrap();
    assert_eq!(read_entry.value, value);

    assert!(!read_entry.is_dirty);

    assert!(read_entry.created_at > before_creation);
    assert!(read_entry.last_accessed > read_entry.created_at);
}

pub async fn trigger_prune<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    for i in 0..=PRUNE_CAPACITY {
        let key = format!("key{i}");
        let value = format!("value{i}");
        cache
            .write(key, value, |_, _| true, Overwrite::Deny)
            .await
            .unwrap();
    }

    for i in PRUNE_CAPACITY + 1..2 * PRUNE_CAPACITY {
        let key = format!("key{i}");
        let value = format!("value{i}");
        cache
            .write(key, value, |_, _| true, Overwrite::Deny)
            .await
            .unwrap();
        assert_eq!(cache.size().await.unwrap(), PRUNE_CAPACITY + 1);
    }
}

pub async fn write_if_absent_when_absent<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let key = "key1".to_string();
    let value = "value1".to_string();
    cache
        .write_if_absent(key.clone(), value.clone(), |_, _| false)
        .await
        .unwrap();

    let entries = cache.entry_map().await.unwrap();
    let entry = entries.get(&key).unwrap();
    assert_eq!(entry.value, value);
}

pub async fn write_if_absent_when_present<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let key = "key1".to_string();
    cache
        .write(
            key.clone(),
            "original".to_string(),
            |_, _| false,
            Overwrite::Allow,
        )
        .await
        .unwrap();

    cache
        .write_if_absent(key.clone(), "replacement".to_string(), |_, _| false)
        .await
        .unwrap();

    let entries = cache.entry_map().await.unwrap();
    let entry = entries.get(&key).unwrap();
    assert_eq!(entry.value, "original");
}

pub async fn delete_missing<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let key = "1234567890".to_string();
    cache.delete(key.clone()).await.unwrap();
}

pub async fn delete_exists<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let key = "1234567890".to_string();
    let value = "value".to_string();
    cache
        .write(key.clone(), value.clone(), |_, _| false, Overwrite::Deny)
        .await
        .unwrap();

    cache.delete(key.clone()).await.unwrap();
    let error = cache.read(key.clone()).await.unwrap_err();
    assert!(matches!(error, CacheErr::CacheElementNotFound(_)));
}

pub async fn prune_empty_cache<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    cache.prune().await.unwrap();
}

pub async fn prune_cache_equal_to_max_size<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    for i in 0..PRUNE_CAPACITY {
        let key = format!("key{i}");
        let value = format!("value{i}");
        cache
            .write(key, value, |_, _| true, Overwrite::Deny)
            .await
            .unwrap();
    }

    cache.prune().await.unwrap();

    for i in 0..PRUNE_CAPACITY {
        let key = format!("key{i}");
        let value = cache.read(key).await.unwrap();
        assert_eq!(value, format!("value{i}"));
    }
}

pub async fn prune_remove_oldest_entries<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    for i in 0..2 * PRUNE_CAPACITY {
        let key = format!("key{i}");
        let value = format!("value{i}");
        cache
            .write(key, value, |_, _| true, Overwrite::Deny)
            .await
            .unwrap();
    }

    cache.prune().await.unwrap();

    for i in 0..PRUNE_CAPACITY {
        let key = format!("key{i}");
        cache.read(key).await.unwrap_err();
    }

    for i in PRUNE_CAPACITY..2 * PRUNE_CAPACITY {
        let key = format!("key{i}");
        let value = cache.read(key).await.unwrap();
        assert_eq!(value, format!("value{i}"));
    }
}
