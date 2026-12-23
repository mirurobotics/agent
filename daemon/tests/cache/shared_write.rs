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
