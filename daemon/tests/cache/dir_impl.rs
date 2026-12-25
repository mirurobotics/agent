// standard crates
use std::path::PathBuf;

// internal crates
use crate::test_utils::filesys::{dirs as test_dirs, files as test_files};
use miru_daemon::cache::{CacheErr, CacheImpl, DirCacheImpl};
use miru_daemon::filesys::{dirs, Overwrite, PathExt};

// external crates
#[allow(unused_imports)]
use tracing::{debug, error, info, trace, warn};

type TestCache = DirCacheImpl<String, String>;

#[tokio::test]
async fn new() {
    let tmp = test_dirs::temp("testing").unwrap();
    let dir = tmp.subdir(PathBuf::from("cache"));
    let _ = TestCache::new(dir.clone(), 1000).await.unwrap();
    assert!(dir.exists());

    let _ = TestCache::new(dir.clone(), 1000).await.unwrap();
}

#[tokio::test]
async fn prune_invalid_entries_reduces_below_capacity() {
    let tmp = test_dirs::temp("testing").unwrap();
    let dir = tmp.subdir(PathBuf::from("cache"));
    let mut cache = TestCache::new(dir.clone(), 5).await.unwrap();

    for i in 0..3 {
        let key = format!("key{i}");
        let value = format!("value{i}");
        cache
            .write(key, value, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();
    }

    for i in 0..3 {
        let invalid_file = dir.file(&format!("invalid{i}.json"));
        test_files::seed(&invalid_file, "not valid json").await;
    }

    assert_eq!(cache.size().await.unwrap(), 6);

    cache.prune().await.unwrap();

    for i in 0..3 {
        let key = format!("key{i}");
        let value = cache.read(&key).await.unwrap();
        assert_eq!(value, format!("value{i}"));
    }

    assert_eq!(cache.size().await.unwrap(), 3);
}

#[tokio::test]
async fn corrupt_entry_fails_lookups_but_not_listings() {
    let tmp = test_dirs::temp("testing").unwrap();
    let mut cache = TestCache::new(tmp.to_dir(), 5).await.unwrap();
    let key = "corrupt".to_string();
    test_files::seed(&tmp.file("corrupt.json"), "not valid json").await;
    cache
        .write(
            "valid".to_string(),
            "value".to_string(),
            |_, _| false,
            Overwrite::Allow,
        )
        .await
        .unwrap();

    assert!(is_filesys_err(cache.read(&key).await));
    assert!(is_filesys_err(cache.read_optional(&key).await));
    assert!(is_filesys_err(cache.read_entry(&key).await));
    assert_eq!(cache.values().await.unwrap(), vec!["value"]);
}

#[tokio::test]
async fn removed_dir_is_empty_but_cannot_be_listed() {
    let tmp = test_dirs::temp("testing").unwrap();
    let dir = tmp.subdir("cache");
    let mut cache = TestCache::new(dir.clone(), 5).await.unwrap();
    dirs::delete(&dir).await.unwrap();

    assert_eq!(cache.size().await.unwrap(), 0);
    assert!(is_filesys_err(cache.entries().await));
    assert!(is_filesys_err(cache.values().await));
    assert!(is_filesys_err(cache.entry_map().await));
    assert!(is_filesys_err(cache.value_map().await));
    assert!(is_filesys_err(cache.find_where(|_| true).await));
    assert!(is_filesys_err(cache.prune_invalid_entries().await));
}

fn is_filesys_err<T>(result: Result<T, CacheErr>) -> bool {
    matches!(result, Err(CacheErr::FileSysErr(_)))
}
