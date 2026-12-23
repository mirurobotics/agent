// internal crates
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::cache::FileCacheImpl;
use miru_daemon::filesys::PathExt;

// external crates
#[allow(unused_imports)]
use tracing::{debug, error, info, trace, warn};

type TestCache = FileCacheImpl<String, String>;

pub mod new {
    use super::*;

    #[tokio::test]
    async fn new() {
        let tmp = test_dirs::temp("testing").unwrap();
        let file = tmp.file("cache.json");
        TestCache::new(file.clone(), 1000).await.unwrap();
        assert!(file.exists());

        TestCache::new(file.clone(), 1000).await.unwrap();
    }
}
