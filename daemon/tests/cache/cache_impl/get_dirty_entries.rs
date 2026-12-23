// internal crates
use super::*;

pub async fn get_dirty_entries<ImplT>((_tmp, mut cache): (TempDir, ImplT))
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

    let dirty_entries = cache.get_dirty_entries().await.unwrap();
    assert_eq!(dirty_entries.len(), 10);

    for i in 10..20 {
        let key = format!("key{i}");
        let value = format!("value{i}");
        cache
            .write(key, value, |_, _| false, Overwrite::Deny)
            .await
            .unwrap();
    }

    let dirty_entries = cache.get_dirty_entries().await.unwrap();
    assert_eq!(dirty_entries.len(), 10);
}
