// internal crates
use super::*;

pub async fn doesnt_exist<ImplT>((_tmp, mut cache): (TempDir, ImplT))
where
    ImplT: CacheImpl<String, String>,
{
    assert!(matches!(
        cache.read(&"1234567890".to_string()).await.unwrap_err(),
        CacheErr::CacheElementNotFound { .. }
    ));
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
    let read_value = cache.read(&key).await.unwrap();
    assert_eq!(read_value, value);

    let after_read = Utc::now();
    let entries = cache.entry_map().await.unwrap();
    assert!(entries.get(&key).unwrap().last_accessed > before_read);
    assert!(entries.get(&key).unwrap().last_accessed < after_read);
}
