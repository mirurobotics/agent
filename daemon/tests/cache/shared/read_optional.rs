// internal crates
use super::*;

pub async fn doesnt_exist_impl<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let key = "1234567890".to_string();
    let read_value = cache.read_optional(key.clone()).await.unwrap();
    assert_eq!(read_value, None);
}

pub async fn exists_impl<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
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
