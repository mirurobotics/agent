// internal crates
use crate::actor::SpawnedActor;
use crate::cache::{
    command::Command,
    errors::CacheErr,
    file_impl::FileCacheImpl,
    shared::{Cache, CacheKey, CacheValue},
    worker::Worker,
};
use crate::filesys::file::File;

// external crates
use tokio::sync::mpsc;

pub type FileCache<K, V> = Cache<FileCacheImpl<K, V>, K, V>;

impl<K, V> FileCache<K, V>
where
    K: CacheKey,
    V: CacheValue,
{
    pub async fn spawn(
        buffer_size: usize,
        file: File,
        capacity: usize,
    ) -> Result<SpawnedActor<Self>, CacheErr> {
        let (sender, receiver) = mpsc::channel::<Command<K, V>>(buffer_size);
        let worker = Worker {
            cache: FileCacheImpl::new(file, capacity).await?,
            receiver,
        };
        Ok(SpawnedActor {
            handle: Self::new(sender),
            worker_task: tokio::spawn(worker.run()),
        })
    }
}
