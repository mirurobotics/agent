// internal crates
use super::*;

pub async fn size_impl<F, Fut, ImplT>(new_cache: F)
where
    F: Fn() -> Fut + Clone,
    Fut: Future<
        Output = (
            crate::test_utils::filesys::dirs::TempDir,
            Cache<ImplT, String, String>,
            JoinHandle<()>,
        ),
    >,
    ImplT: CacheImpl<String, String>,
{
    let (_tmp, cache, _) = new_cache().await;
    assert_eq!(cache.size().await.unwrap(), 0);

    write_entries(&cache, 0..10, Overwrite::Deny).await;
    assert_eq!(cache.size().await.unwrap(), 10);

    write_entries(&cache, 10..20, Overwrite::Deny).await;
    assert_eq!(cache.size().await.unwrap(), 20);

    write_entries(&cache, 5..15, Overwrite::Allow).await;
    assert_eq!(cache.size().await.unwrap(), 20);
}

async fn write_entries<ImplT>(
    cache: &Cache<ImplT, String, String>,
    ids: Range<usize>,
    overwrite: Overwrite,
) where
    ImplT: CacheImpl<String, String>,
{
    for i in ids {
        let key = format!("key{i}");
        let value = format!("value{i}");
        cache
            .write(key, value, |_, _| true, overwrite)
            .await
            .unwrap();
    }
}
