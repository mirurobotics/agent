// standard crates
use std::collections::HashMap;

// internal crates
use crate::cache::{entry::CacheEntry, errors::CacheErr};
use crate::filesys::Overwrite;

// external crates
use serde::de::DeserializeOwned;
use serde::Serialize;
use tokio::sync::oneshot;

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
