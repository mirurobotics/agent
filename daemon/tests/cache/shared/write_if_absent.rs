// internal crates
use super::*;

pub async fn inserts_when_absent<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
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

pub async fn noop_when_present<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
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
