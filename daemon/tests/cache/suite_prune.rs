// internal crates
use super::*;

pub async fn empty_cache(mut cache: impl CacheFixture) {
    cache.prune().await.unwrap();
}

pub async fn cache_equal_to_max_size(mut cache: impl CacheFixture) {
    for i in 0..PRUNE_CAPACITY {
        let key = format!("key{i}");
        let value = format!("value{i}");
        cache
            .write(key, value, |_, _| true, Overwrite::Deny)
            .await
            .unwrap();
    }

    cache.prune().await.unwrap();

    for i in 0..PRUNE_CAPACITY {
        let key = format!("key{i}");
        let value = cache.read(&key).await.unwrap();
        assert_eq!(value, format!("value{i}"));
    }
}

pub async fn remove_oldest_entries(mut cache: impl CacheFixture) {
    for i in 0..2 * PRUNE_CAPACITY {
        let key = format!("key{i}");
        let value = format!("value{i}");
        cache
            .write(key, value, |_, _| true, Overwrite::Deny)
            .await
            .unwrap();
    }

    cache.prune().await.unwrap();

    for i in 0..PRUNE_CAPACITY {
        let key = format!("key{i}");
        cache.read(&key).await.unwrap_err();
    }

    for i in PRUNE_CAPACITY..2 * PRUNE_CAPACITY {
        let key = format!("key{i}");
        let value = cache.read(&key).await.unwrap();
        assert_eq!(value, format!("value{i}"));
    }
}
