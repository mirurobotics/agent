// internal crates
use super::*;

pub async fn find_where<ImplT>((_tmp, mut cache): (TempDir, ImplT))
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

    let entries = cache.entry_map().await.unwrap();
    assert!(entries.get("key5").unwrap().last_accessed > after_write);

    let found = cache.find_where(|value| value != "value5").await.unwrap();
    assert_eq!(found.len(), 9);
}
