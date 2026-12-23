// internal crates
use super::*;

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
