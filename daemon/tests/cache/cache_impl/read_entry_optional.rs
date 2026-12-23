// internal crates
use super::*;

pub async fn doesnt_exist_impl<F, Fut, ImplT>(new_cache: F)
where
    F: Fn() -> Fut + Clone,
    Fut: Future<Output = (crate::test_utils::filesys::dirs::TempDir, ImplT)>,
    ImplT: CacheImpl<String, String>,
{
    let (_tmp, mut cache) = new_cache().await;
    let result = cache
        .read_entry_optional(&"1234567890".to_string())
        .await
        .unwrap();
    assert!(result.is_none());
}

pub async fn exists_impl<F, Fut, ImplT>(new_cache: F)
where
    F: Fn() -> Fut + Clone,
    Fut: Future<Output = (crate::test_utils::filesys::dirs::TempDir, ImplT)>,
    ImplT: CacheImpl<String, String>,
{
    let (_tmp, mut cache) = new_cache().await;

    let key = "key".to_string();
    let value = "value".to_string();
    let before_write = Utc::now();
    cache
        .write(key.clone(), value.clone(), |_, _| false, Overwrite::Deny)
        .await
        .unwrap();

    let before_read = Utc::now();
    let read_entry = cache.read_entry_optional(&key).await.unwrap().unwrap();

    assert!(read_entry.created_at > before_write);
    assert!(read_entry.last_accessed > read_entry.created_at);
    assert!(read_entry.last_accessed > before_read);

    let expected_entry = CacheEntry {
        key,
        value,
        created_at: read_entry.created_at,
        last_accessed: read_entry.last_accessed,
        is_dirty: false,
    };
    assert_eq!(read_entry, expected_entry);
}
