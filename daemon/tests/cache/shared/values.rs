// internal crates
use super::*;

pub async fn values_impl<F, Fut, ImplT>(new_cache: F)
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
    let result = cache.values().await.unwrap();
    assert_eq!(result.len(), 0);

    let key1 = "key1".to_string();
    let value1 = "value1".to_string();
    cache
        .write(key1.clone(), value1.clone(), |_, _| true, Overwrite::Deny)
        .await
        .unwrap();
    let key2 = "key2".to_string();
    let value2 = "value2".to_string();
    cache
        .write(key2.clone(), value2.clone(), |_, _| true, Overwrite::Deny)
        .await
        .unwrap();

    let mut result = cache.values().await.unwrap();
    result.sort();
    assert_eq!(result.len(), 2);
    assert_eq!(result[0], value1);
    assert_eq!(result[1], value2);
}
