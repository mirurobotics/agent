// internal crates
use crate::actor::SpawnedActor;
use crate::cache::{
    command::Command,
    dir_impl::DirCacheImpl,
    errors::CacheErr,
    shared::{Cache, CacheKey, CacheValue},
    worker::Worker,
};
use crate::filesys::dir::Dir;

// external crates
use tokio::sync::mpsc;

pub type DirCache<K, V> = Cache<DirCacheImpl<K, V>, K, V>;

impl<K, V> DirCache<K, V>
where
    K: CacheKey,
    V: CacheValue,
{
    pub async fn spawn(
        buffer_size: usize,
        dir: Dir,
        capacity: usize,
    ) -> Result<SpawnedActor<Self>, CacheErr> {
        let (sender, receiver) = mpsc::channel::<Command<K, V>>(buffer_size);
        let worker = Worker {
            cache: DirCacheImpl::new(dir, capacity).await?,
            receiver,
        };
        Ok(SpawnedActor {
            handle: Self::new(sender),
            worker_task: tokio::spawn(worker.run()),
        })
    }
}
