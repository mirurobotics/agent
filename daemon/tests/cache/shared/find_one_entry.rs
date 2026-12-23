// internal crates
use super::*;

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
