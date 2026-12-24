// standard crates
use std::path::PathBuf;

// internal crates
use super::shared::SpawnedCache;
use crate::shared_cache_tests;
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::cache::{DirCache, DirCacheImpl};
use miru_daemon::filesys::{files, Overwrite, PathExt, WriteOptions};

// external crates
#[allow(unused_imports)]
use tracing::{debug, error, info, trace, warn};

type TestCache = DirCache<String, String>;

async fn spawn_cache() -> SpawnedCache<DirCacheImpl<String, String>> {
    spawn_cache_with_capacity(1000).await
}

shared_cache_tests!(spawn_cache, spawn_cache_with_capacity);

#[tokio::test]
async fn spawn() {
    let tmp = test_dirs::temp("testing").unwrap();
    let dir = tmp.subdir(PathBuf::from("cache"));
    let _ = TestCache::spawn(32, dir.clone(), 1000).await.unwrap();
    assert!(dir.exists());

    let _ = TestCache::spawn(32, dir.clone(), 1000).await.unwrap();
}

#[tokio::test]
async fn prune_invalid_entries() {
    let tmp = test_dirs::temp("testing").unwrap();
    let dir = tmp.subdir(PathBuf::from("cache"));
    let cache = TestCache::spawn(32, dir.clone(), 10).await.unwrap().handle;

    let invalid_json_file = dir.file("invalid.json");
    files::write_string(
        &invalid_json_file,
        "invalid json",
        WriteOptions::OVERWRITE_NONATOMIC,
    )
    .await
    .unwrap();

    for i in 0..10 {
        let key = format!("key{i}");
        let value = format!("value{i}");
        cache
            .write(key, value, |_, _| true, Overwrite::Deny)
            .await
            .unwrap();
    }

    cache.prune().await.unwrap();

    assert!(!invalid_json_file.exists());

    for i in 0..10 {
        let key = format!("key{i}");
        let value = cache.read(key).await.unwrap();
        assert_eq!(value, format!("value{i}"));
    }
}

async fn spawn_cache_with_capacity(capacity: usize) -> SpawnedCache<DirCacheImpl<String, String>> {
    let tmp = test_dirs::temp("testing").unwrap();
    let dir = tmp.subdir(PathBuf::from("cache"));
    let actor = TestCache::spawn(32, dir, capacity).await.unwrap();
    SpawnedCache {
        _dir: tmp,
        cache: actor.handle,
        worker_task: actor.worker_task,
    }
}
