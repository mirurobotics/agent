// internal crates
use super::*;

pub async fn read_missing<ImplT>(SpawnedCache { cache, .. }: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    assert!(matches!(
        cache.read("1234567890".to_string()).await.unwrap_err(),
        CacheErr::CacheElementNotFound(_)
    ));
}

pub async fn read_exists<ImplT>(SpawnedCache { cache, .. }: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let key = "1234567890".to_string();
    let value = "value".to_string();
    cache
        .write(key.clone(), value.clone(), |_, _| true, Overwrite::Deny)
        .await
        .unwrap();

    let before_read = Utc::now();
    let read_value = cache.read(key.clone()).await.unwrap();
    assert_eq!(read_value, value);

    let after_read = Utc::now();
    let entries = cache.entries().await.unwrap();
    let entry = entries.iter().find(|item| item.key == key).unwrap();
    assert!(entry.last_accessed > before_read);
    assert!(entry.last_accessed < after_read);
}

pub async fn read_optional_missing<ImplT>(SpawnedCache { cache, .. }: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let key = "1234567890".to_string();
    let read_value = cache.read_optional(key.clone()).await.unwrap();
    assert_eq!(read_value, None);
}

pub async fn read_optional_exists<ImplT>(SpawnedCache { cache, .. }: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let key = "1234567890".to_string();
    let value = "value".to_string();
    cache
        .write(key.clone(), value.clone(), |_, _| true, Overwrite::Deny)
        .await
        .unwrap();
    let before_read = Utc::now();
    let read_value = cache.read_optional(key.clone()).await.unwrap();
    assert_eq!(read_value, Some(value));

    let after_read = Utc::now();
    let entries = cache.entries().await.unwrap();
    let entry = entries.iter().find(|item| item.key == key).unwrap();
    assert!(entry.last_accessed > before_read);
    assert!(entry.last_accessed < after_read);
}

pub async fn read_entry_missing<ImplT>(SpawnedCache { cache, .. }: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    assert!(matches!(
        cache
            .read_entry("1234567890".to_string())
            .await
            .unwrap_err(),
        CacheErr::CacheElementNotFound { .. }
    ));
}

pub async fn read_entry_exists<ImplT>(SpawnedCache { cache, .. }: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let key = "key".to_string();
    let value = "value".to_string();
    let before_write = Utc::now();
    cache
        .write(key.clone(), value.clone(), |_, _| false, Overwrite::Deny)
        .await
        .unwrap();

    let before_read = Utc::now();
    let read_entry = cache.read_entry(key.clone()).await.unwrap();

    assert!(read_entry.created_at > before_write);
    assert!(read_entry.last_accessed > read_entry.created_at);
    assert!(read_entry.last_accessed > before_read);

    let expected_entry = CacheEntry {
        key,
        value,
        created_at: read_entry.created_at,
        last_accessed: read_entry.last_accessed,
        is_dirty: false,
    };
    assert_eq!(read_entry, expected_entry);
}

pub async fn read_entry_optional_missing<ImplT>(SpawnedCache { cache, .. }: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let result = cache
        .read_entry_optional("1234567890".to_string())
        .await
        .unwrap();
    assert!(result.is_none());
}

pub async fn read_entry_optional_exists<ImplT>(SpawnedCache { cache, .. }: SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let key = "key".to_string();
    let value = "value".to_string();
    let before_write = Utc::now();
    cache
        .write(key.clone(), value.clone(), |_, _| false, Overwrite::Deny)
        .await
        .unwrap();

    let before_read = Utc::now();
    let read_entry = cache
        .read_entry_optional(key.clone())
        .await
        .unwrap()
        .unwrap();

    assert!(read_entry.created_at > before_write);
    assert!(read_entry.last_accessed > read_entry.created_at);
    assert!(read_entry.last_accessed > before_read);

    let expected_entry = CacheEntry {
        key,
        value,
        created_at: read_entry.created_at,
        last_accessed: read_entry.last_accessed,
        is_dirty: false,
    };
    assert_eq!(read_entry, expected_entry);
}
