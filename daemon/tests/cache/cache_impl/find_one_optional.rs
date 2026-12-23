// internal crates
use super::*;

pub async fn find_one_optional<ImplT>((_tmp, mut cache): (TempDir, ImplT))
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

    let entries = cache.entry_map().await.unwrap();
    assert!(entries.get("key5").unwrap().last_accessed > after_write);

    let err = cache
        .find_one_optional("not value5", |value| value != "value5")
        .await
        .unwrap_err();
    assert!(matches!(err, CacheErr::FoundTooManyCacheElements { .. }));
}
