// internal crates
use super::*;

pub async fn doesnt_exist<ImplT>((_tmp, mut cache): (TempDir, ImplT))
where
    ImplT: CacheImpl<String, String>,
{
    let key = "1234567890".to_string();
    let read_value = cache.read_optional(&key).await.unwrap();
    assert_eq!(read_value, None);
}

pub async fn exists<ImplT>((_tmp, mut cache): (TempDir, ImplT))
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
    let read_value = cache.read_optional(&key).await.unwrap().unwrap();
    assert_eq!(read_value, value);

    let after_read = Utc::now();
    let entries = cache.entry_map().await.unwrap();
    let entry = entries.get(&key).unwrap();
    assert!(entry.last_accessed > before_read);
    assert!(entry.last_accessed < after_read);
}
