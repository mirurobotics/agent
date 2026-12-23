// internal crates
use crate::cache::harnesses::PRUNE_CAPACITY;
use crate::test_utils::filesys::dirs::TempDir;
use miru_daemon::cache::{Cache, CacheEntry, CacheErr, CacheImpl};
use miru_daemon::filesys::Overwrite;

// external crates
use tokio::task::JoinHandle;

type IsDirty = fn(Option<&CacheEntry<String, String>>, &String) -> bool;

#[allow(async_fn_in_trait)]
pub trait CacheFixture {
    async fn read(&mut self, key: &str) -> Result<String, CacheErr>;

    async fn write(
        &mut self,
        key: String,
        value: String,
        is_dirty: IsDirty,
        overwrite: Overwrite,
    ) -> Result<(), CacheErr>;

    async fn prune(&mut self) -> Result<(), CacheErr>;
}

impl<ImplT> CacheFixture for (TempDir, ImplT)
where
    ImplT: CacheImpl<String, String>,
{
    async fn read(&mut self, key: &str) -> Result<String, CacheErr> {
        self.1.read(&key.to_string()).await
    }

    async fn write(
        &mut self,
        key: String,
        value: String,
        is_dirty: IsDirty,
        overwrite: Overwrite,
    ) -> Result<(), CacheErr> {
        self.1.write(key, value, is_dirty, overwrite).await
    }

    async fn prune(&mut self) -> Result<(), CacheErr> {
        self.1.prune().await
    }
}

impl<ImplT> CacheFixture for (TempDir, Cache<ImplT, String, String>, JoinHandle<()>)
where
    ImplT: CacheImpl<String, String>,
{
    async fn read(&mut self, key: &str) -> Result<String, CacheErr> {
        self.1.read(key.to_string()).await
    }

    async fn write(
        &mut self,
        key: String,
        value: String,
        is_dirty: IsDirty,
        overwrite: Overwrite,
    ) -> Result<(), CacheErr> {
        self.1.write(key, value, is_dirty, overwrite).await
    }

    async fn prune(&mut self) -> Result<(), CacheErr> {
        self.1.prune().await
    }
}

#[path = "suite_prune.rs"]
pub mod prune;
