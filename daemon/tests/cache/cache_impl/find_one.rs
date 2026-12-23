// internal crates
use super::*;

pub async fn find_one<ImplT>((_tmp, mut cache): (TempDir, ImplT))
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
    assert!(matches!(error, CacheErr::CacheElementNotFound { .. }));

    let found = cache
        .find_one("value5", |value| value == "value5")
        .await
        .unwrap();
    assert_eq!(found, "value5");

    let entries = cache.entry_map().await.unwrap();
    assert!(entries.get("key5").unwrap().last_accessed > after_write);

    let err = cache
        .find_one("not value5", |value| value != "value5")
        .await
        .unwrap_err();
    assert!(matches!(err, CacheErr::FoundTooManyCacheElements { .. }));
}
