// internal crates
use super::*;

pub async fn size_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
where
    ImplT: CacheImpl<String, String>,
{
    assert_eq!(cache.size().await.unwrap(), 0);

    for i in 0..10 {
        let key = format!("key{i}");
        let value = format!("value{i}");
        cache
            .write(key, value, |_, _| true, Overwrite::Deny)
            .await
            .unwrap();
    }
    assert_eq!(cache.size().await.unwrap(), 10);

    for i in 0..10 {
        let key = format!("key{}", i + 10);
        let value = format!("value{}", i + 10);
        cache
            .write(key, value, |_, _| true, Overwrite::Deny)
            .await
            .unwrap();
    }
    assert_eq!(cache.size().await.unwrap(), 20);

    for i in 0..10 {
        let key = format!("key{}", i + 5);
        let value = format!("value{}", i + 5);
        cache
            .write(key, value, |_, _| true, Overwrite::Allow)
            .await
            .unwrap();
    }
    assert_eq!(cache.size().await.unwrap(), 20);
}
