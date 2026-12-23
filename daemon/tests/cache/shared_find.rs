// internal crates
use super::*;

pub async fn find_where<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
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

    let after_write = Utc::now();

    let found = cache.find_where(|value| value == "value10").await.unwrap();
    assert!(found.is_empty());

    let found = cache.find_where(|value| value == "value5").await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0], "value5");

    let entries = cache.entries().await.unwrap();
    let entry = entries.iter().find(|item| item.value == "value5").unwrap();
    assert!(entry.last_accessed > after_write);

    let found = cache.find_where(|value| value != "value5").await.unwrap();
    assert_eq!(found.len(), 9);
}

pub async fn find_entries_where<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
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

    let after_write = Utc::now();

    let found = cache
        .find_entries_where(|entry| entry.key == "key10")
        .await
        .unwrap();
    assert!(found.is_empty());

    let found = cache
        .find_entries_where(|entry| entry.key == "key5")
        .await
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].key, "key5");

    assert!(found[0].last_accessed > after_write);

    let found = cache
        .find_entries_where(|entry| entry.key != "key5")
        .await
        .unwrap();
    assert_eq!(found.len(), 9);
}

pub async fn find_one<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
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

    let after_write = Utc::now();

    let error = cache
        .find_one("value10", |value| value == "value10")
        .await
        .unwrap_err();
    assert!(matches!(error, CacheErr::CacheElementNotFound(_)));

    let found = cache
        .find_one("value5", |value| value == "value5")
        .await
        .unwrap();
    assert_eq!(found, "value5");

    let entries = cache.entries().await.unwrap();
    let entry = entries.iter().find(|item| item.value == "value5").unwrap();
    assert!(entry.last_accessed > after_write);

    let err = cache
        .find_one("not value5", |value| value != "value5")
        .await
        .unwrap_err();
    assert!(matches!(err, CacheErr::FoundTooManyCacheElements(_)));
}

pub async fn find_one_optional<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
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

    let after_write = Utc::now();

    let found = cache
        .find_one_optional("value10", |value| value == "value10")
        .await
        .unwrap();
    assert!(found.is_none());

    let found = cache
        .find_one_optional("value5", |value| value == "value5")
        .await
        .unwrap();
    assert!(found.is_some());
    assert_eq!(found.unwrap(), "value5");

    let entries = cache.entries().await.unwrap();
    let entry = entries.iter().find(|item| item.value == "value5").unwrap();
    assert!(entry.last_accessed > after_write);

    let err = cache
        .find_one_optional("not value5", |value| value != "value5")
        .await
        .unwrap_err();
    assert!(matches!(err, CacheErr::FoundTooManyCacheElements(_)));
}

pub async fn find_one_entry<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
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

    let after_write = Utc::now();

    let error = cache
        .find_one_entry("key10", |entry| entry.key == "key10")
        .await
        .unwrap_err();
    assert!(matches!(error, CacheErr::CacheElementNotFound { .. }));

    let found = cache
        .find_one_entry("key5", |entry| entry.key == "key5")
        .await
        .unwrap();
    assert_eq!(found.key, "key5");

    assert!(found.last_accessed > after_write);

    let err = cache
        .find_one_entry("not key5", |entry| entry.key != "key5")
        .await
        .unwrap_err();
    assert!(matches!(err, CacheErr::FoundTooManyCacheElements { .. }));
}

pub async fn find_one_entry_optional<ImplT>((_tmp, cache, _): SpawnedCache<ImplT>)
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

    let after_write = Utc::now();

    let found = cache
        .find_one_entry_optional("key10", |entry| entry.key == "key10")
        .await
        .unwrap();
    assert!(found.is_none());

    let found = cache
        .find_one_entry_optional("key5", |entry| entry.key == "key5")
        .await
        .unwrap();
    assert!(found.is_some());
    assert_eq!(found.clone().unwrap().key, "key5");

    assert!(found.unwrap().last_accessed > after_write);

    let err = cache
        .find_one_entry_optional("not key5", |entry| entry.key != "key5")
        .await
        .unwrap_err();
    assert!(matches!(err, CacheErr::FoundTooManyCacheElements { .. }));
}
