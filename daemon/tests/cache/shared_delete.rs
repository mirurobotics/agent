// internal crates
use super::*;

pub async fn doesnt_exist<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
where
    ImplT: CacheImpl<String, String>,
{
    let key = "1234567890".to_string();
    cache.delete(key.clone()).await.unwrap();
}

pub async fn exists<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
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
