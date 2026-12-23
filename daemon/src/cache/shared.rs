// standard crates
use std::collections::HashMap;
use std::fmt::Debug;

// internal crates
use crate::cache::{
    cache_impl::{CacheImpl, CacheKeyImpl, CacheValueImpl},
    entry::CacheEntry,
    errors::{CacheErr, ReceiveActorMessageErr, SendActorMessageErr},
};
use crate::filesys::Overwrite;
use crate::trace;

// external crates
use serde::de::DeserializeOwned;
use serde::Serialize;
use tokio::sync::mpsc::Sender;
use tokio::sync::oneshot;
use tracing::info;

pub trait CacheKey: CacheKeyImpl + Send + Sync + 'static {}

impl<K> CacheKey for K where K: CacheKeyImpl + Send + Sync + 'static {}

pub trait CacheValue: CacheValueImpl + Send + Sync + 'static {}

impl<V> CacheValue for V where V: CacheValueImpl + Send + Sync + 'static {}

// ============================== WORKER COMMANDS ================================== //
type QueryEntryFilter<K, V> = Box<dyn Fn(&CacheEntry<K, V>) -> bool + Send + Sync>;
type QueryValueFilter<V> = Box<dyn Fn(&V) -> bool + Send + Sync>;
type IsDirty<K, V> = Box<dyn Fn(Option<&CacheEntry<K, V>>, &V) -> bool + Send + Sync>;
type CacheEntryMap<K, V> = HashMap<K, CacheEntry<K, V>>;

pub enum Command<K, V>
where
    K: Clone + Send + Sync + ToString + Serialize + DeserializeOwned,
    V: Clone + Send + Sync + Serialize + DeserializeOwned,
{
    Shutdown {
        respond_to: oneshot::Sender<Result<(), CacheErr>>,
    },
    ReadEntryOptional {
        key: K,
        respond_to: oneshot::Sender<Result<Option<CacheEntry<K, V>>, CacheErr>>,
    },
    ReadEntry {
        key: K,
        respond_to: oneshot::Sender<Result<CacheEntry<K, V>, CacheErr>>,
    },
    ReadOptional {
        key: K,
        respond_to: oneshot::Sender<Result<Option<V>, CacheErr>>,
    },
    Read {
        key: K,
        respond_to: oneshot::Sender<Result<V, CacheErr>>,
    },
    Write {
        key: K,
        value: V,
        is_dirty: IsDirty<K, V>,
        overwrite: Overwrite,
        respond_to: oneshot::Sender<Result<(), CacheErr>>,
    },
    WriteIfAbsent {
        key: K,
        value: V,
        is_dirty: IsDirty<K, V>,
        respond_to: oneshot::Sender<Result<(), CacheErr>>,
    },
    Delete {
        key: K,
        respond_to: oneshot::Sender<Result<(), CacheErr>>,
    },
    Prune {
        respond_to: oneshot::Sender<Result<(), CacheErr>>,
    },
    Size {
        respond_to: oneshot::Sender<Result<usize, CacheErr>>,
    },
    Entries {
        respond_to: oneshot::Sender<Result<Vec<CacheEntry<K, V>>, CacheErr>>,
    },
    Values {
        respond_to: oneshot::Sender<Result<Vec<V>, CacheErr>>,
    },
    EntryMap {
        respond_to: oneshot::Sender<Result<CacheEntryMap<K, V>, CacheErr>>,
    },
    ValueMap {
        respond_to: oneshot::Sender<Result<HashMap<K, V>, CacheErr>>,
    },
    FindEntriesWhere {
        filter: QueryEntryFilter<K, V>,
        respond_to: oneshot::Sender<Result<Vec<CacheEntry<K, V>>, CacheErr>>,
    },
    FindWhere {
        filter: QueryValueFilter<V>,
        respond_to: oneshot::Sender<Result<Vec<V>, CacheErr>>,
    },
    FindOneEntryOptional {
        filter_name: &'static str,
        filter: QueryEntryFilter<K, V>,
        respond_to: oneshot::Sender<Result<Option<CacheEntry<K, V>>, CacheErr>>,
    },
    FindOneOptional {
        filter_name: &'static str,
        filter: QueryValueFilter<V>,
        respond_to: oneshot::Sender<Result<Option<V>, CacheErr>>,
    },
    FindOneEntry {
        filter_name: &'static str,
        filter: QueryEntryFilter<K, V>,
        respond_to: oneshot::Sender<Result<CacheEntry<K, V>, CacheErr>>,
    },
    FindOne {
        filter_name: &'static str,
        filter: QueryValueFilter<V>,
        respond_to: oneshot::Sender<Result<V, CacheErr>>,
    },
    GetDirtyEntries {
        respond_to: oneshot::Sender<Result<Vec<CacheEntry<K, V>>, CacheErr>>,
    },
}

// ==================================== CACHE ====================================== //
#[derive(Debug)]
pub struct Cache<ImplT, K, V>
where
    ImplT: CacheImpl<K, V>,
    K: CacheKey,
    V: CacheValue,
{
    sender: Sender<Command<K, V>>,
    _phantom: std::marker::PhantomData<ImplT>,
}

impl<ImplT, K, V> Cache<ImplT, K, V>
where
    ImplT: CacheImpl<K, V>,
    K: CacheKey,
    V: CacheValue,
{
    pub fn new(sender: Sender<Command<K, V>>) -> Self {
        Self {
            sender,
            _phantom: std::marker::PhantomData,
        }
    }
}

impl<ImplT, K, V> Cache<ImplT, K, V>
where
    ImplT: CacheImpl<K, V>,
    K: CacheKey,
    V: CacheValue,
{
    pub async fn shutdown(&self) -> Result<(), CacheErr> {
        info!("Shutting down {} cache...", std::any::type_name::<V>());
        self.send_command(|tx| Command::Shutdown { respond_to: tx })
            .await??;
        info!("{} cache shutdown complete", std::any::type_name::<V>());
        Ok(())
    }

    pub async fn read_entry_optional(&self, key: K) -> Result<Option<CacheEntry<K, V>>, CacheErr> {
        self.send_command(|tx| Command::ReadEntryOptional {
            key,
            respond_to: tx,
        })
        .await?
    }

    pub async fn read_entry(&self, key: K) -> Result<CacheEntry<K, V>, CacheErr> {
        self.send_command(|tx| Command::ReadEntry {
            key,
            respond_to: tx,
        })
        .await?
    }

    pub async fn write<F>(
        &self,
        key: K,
        value: V,
        is_dirty: F,
        overwrite: Overwrite,
    ) -> Result<(), CacheErr>
    where
        F: Fn(Option<&CacheEntry<K, V>>, &V) -> bool + Send + Sync + 'static,
    {
        self.send_command(|tx| Command::Write {
            key,
            value,
            is_dirty: Box::new(is_dirty),
            overwrite,
            respond_to: tx,
        })
        .await?
    }

    pub async fn write_if_absent<F>(&self, key: K, value: V, is_dirty: F) -> Result<(), CacheErr>
    where
        F: Fn(Option<&CacheEntry<K, V>>, &V) -> bool + Send + Sync + 'static,
    {
        self.send_command(|tx| Command::WriteIfAbsent {
            key,
            value,
            is_dirty: Box::new(is_dirty),
            respond_to: tx,
        })
        .await?
    }

    pub async fn delete(&self, key: K) -> Result<(), CacheErr> {
        self.send_command(|tx| Command::Delete {
            key,
            respond_to: tx,
        })
        .await?
    }

    pub async fn prune(&self) -> Result<(), CacheErr> {
        self.send_command(|tx| Command::Prune { respond_to: tx })
            .await?
    }

    pub async fn size(&self) -> Result<usize, CacheErr> {
        self.send_command(|tx| Command::Size { respond_to: tx })
            .await?
    }

    pub async fn entries(&self) -> Result<Vec<CacheEntry<K, V>>, CacheErr> {
        self.send_command(|tx| Command::Entries { respond_to: tx })
            .await?
    }

    pub async fn values(&self) -> Result<Vec<V>, CacheErr> {
        self.send_command(|tx| Command::Values { respond_to: tx })
            .await?
    }

    pub async fn entry_map(&self) -> Result<HashMap<K, CacheEntry<K, V>>, CacheErr> {
        self.send_command(|tx| Command::EntryMap { respond_to: tx })
            .await?
    }

    pub async fn value_map(&self) -> Result<HashMap<K, V>, CacheErr> {
        self.send_command(|tx| Command::ValueMap { respond_to: tx })
            .await?
    }

    pub async fn find_entries_where<F>(&self, filter: F) -> Result<Vec<CacheEntry<K, V>>, CacheErr>
    where
        F: Fn(&CacheEntry<K, V>) -> bool + Send + Sync + 'static,
    {
        self.send_command(|tx| Command::FindEntriesWhere {
            filter: Box::new(filter),
            respond_to: tx,
        })
        .await?
    }

    pub async fn find_one_entry_optional<F>(
        &self,
        filter_name: &'static str,
        filter: F,
    ) -> Result<Option<CacheEntry<K, V>>, CacheErr>
    where
        F: Fn(&CacheEntry<K, V>) -> bool + Send + Sync + 'static,
    {
        self.send_command(|tx| Command::FindOneEntryOptional {
            filter_name,
            filter: Box::new(filter),
            respond_to: tx,
        })
        .await?
    }

    pub async fn find_one_entry<F>(
        &self,
        filter_name: &'static str,
        filter: F,
    ) -> Result<CacheEntry<K, V>, CacheErr>
    where
        F: Fn(&CacheEntry<K, V>) -> bool + Send + Sync + 'static,
    {
        self.send_command(|tx| Command::FindOneEntry {
            filter_name,
            filter: Box::new(filter),
            respond_to: tx,
        })
        .await?
    }

    pub async fn get_dirty_entries(&self) -> Result<Vec<CacheEntry<K, V>>, CacheErr> {
        self.send_command(|tx| Command::GetDirtyEntries { respond_to: tx })
            .await?
    }

    pub async fn read(&self, key: K) -> Result<V, CacheErr> {
        self.send_command(|tx| Command::Read {
            key,
            respond_to: tx,
        })
        .await?
    }

    pub async fn read_optional(&self, key: K) -> Result<Option<V>, CacheErr> {
        self.send_command(|tx| Command::ReadOptional {
            key,
            respond_to: tx,
        })
        .await?
    }

    pub async fn find_where<F>(&self, filter: F) -> Result<Vec<V>, CacheErr>
    where
        F: Fn(&V) -> bool + Send + Sync + 'static,
    {
        self.send_command(|tx| Command::FindWhere {
            filter: Box::new(filter),
            respond_to: tx,
        })
        .await?
    }

    pub async fn find_one_optional<F>(
        &self,
        filter_name: &'static str,
        filter: F,
    ) -> Result<Option<V>, CacheErr>
    where
        F: Fn(&V) -> bool + Send + Sync + 'static,
    {
        self.send_command(|tx| Command::FindOneOptional {
            filter_name,
            filter: Box::new(filter),
            respond_to: tx,
        })
        .await?
    }

    pub async fn find_one<F>(&self, filter_name: &'static str, filter: F) -> Result<V, CacheErr>
    where
        F: Fn(&V) -> bool + Send + Sync + 'static,
    {
        self.send_command(|tx| Command::FindOne {
            filter_name,
            filter: Box::new(filter),
            respond_to: tx,
        })
        .await?
    }

    async fn send_command<R>(
        &self,
        cmd: impl FnOnce(oneshot::Sender<R>) -> Command<K, V>,
    ) -> Result<R, CacheErr> {
        let (send, recv) = oneshot::channel();
        self.sender.send(cmd(send)).await.map_err(|err| {
            CacheErr::SendActorMessageErr(SendActorMessageErr {
                source: Box::new(err),
                trace: trace!(),
            })
        })?;
        recv.await.map_err(|err| {
            CacheErr::ReceiveActorMessageErr(ReceiveActorMessageErr {
                source: Box::new(err),
                trace: trace!(),
            })
        })
    }
}
