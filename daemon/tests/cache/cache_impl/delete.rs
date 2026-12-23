// internal crates
use super::*;

pub async fn doesnt_exist<ImplT>((_tmp, mut cache): (TempDir, ImplT))
where
    ImplT: CacheImpl<String, String>,
{
    let key = "1234567890".to_string();
    cache.delete(&key).await.unwrap();
}

pub async fn exists<ImplT>((_tmp, mut cache): (TempDir, ImplT))
where
    ImplT: CacheImpl<String, String>,
{
    let key = "1234567890".to_string();
    let value = "value".to_string();
    cache
        .write(key.clone(), value.clone(), |_, _| false, Overwrite::Deny)
        .await
        .unwrap();

    cache.delete(&key).await.unwrap();

    assert!(matches!(
        cache.read(&key).await.unwrap_err(),
        CacheErr::CacheElementNotFound { .. }
    ));
}
