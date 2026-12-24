// internal crates
use super::shared::SpawnedCache;
use crate::shared_cache_tests;
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::cache::{FileCache, FileCacheImpl};
use miru_daemon::filesys::PathExt;

// external crates
#[allow(unused_imports)]
use tracing::{debug, error, info, trace, warn};

type TestCache = FileCache<String, String>;

async fn spawn_cache() -> SpawnedCache<FileCacheImpl<String, String>> {
    spawn_cache_with_capacity(1000).await
}

async fn spawn_cache_with_capacity(capacity: usize) -> SpawnedCache<FileCacheImpl<String, String>> {
    let tmp = test_dirs::temp("testing").unwrap();
    let file = tmp.file("cache.json");
    let actor = TestCache::spawn(32, file, capacity).await.unwrap();
    SpawnedCache {
        _dir: tmp,
        cache: actor.handle,
        worker_task: actor.worker_task,
    }
}

pub mod spawn {
    use super::*;

    #[tokio::test]
    async fn spawn() {
        let tmp = test_dirs::temp("testing").unwrap();
        let file = tmp.file("cache.json");
        TestCache::spawn(32, file.clone(), 1000).await.unwrap();
        assert!(file.exists());

        TestCache::spawn(32, file.clone(), 1000).await.unwrap();
    }
}

shared_cache_tests!(spawn_cache, spawn_cache_with_capacity);
