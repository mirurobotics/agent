// internal crates
use crate::cache::{
    cache_impl::CacheImpl,
    command::Command,
    shared::{CacheKey, CacheValue},
};

// external crates
use tokio::sync::mpsc::Receiver;
use tracing::error;

macro_rules! dispatch {
    ($self:expr, $method:ident ( $($arg:expr),* ), $respond_to:expr, $msg:expr) => {{
        let result = $self.cache.$method($($arg),*).await;
        if $respond_to.send(result).is_err() {
            error!($msg);
        }
    }};
}

pub struct Worker<ImplT, K, V>
where
    ImplT: CacheImpl<K, V>,
    K: CacheKey,
    V: CacheValue,
{
    pub cache: ImplT,
    pub receiver: Receiver<Command<K, V>>,
}

impl<ImplT, K, V> Worker<ImplT, K, V>
where
    ImplT: CacheImpl<K, V>,
    K: CacheKey,
    V: CacheValue,
{
    // lint:allow(funclen) — actor dispatch table; one arm per Command variant
    pub async fn run(mut self) {
        while let Some(cmd) = self.receiver.recv().await {
            match cmd {
                Command::Shutdown { respond_to } => {
                    respond_to.send(Ok(())).unwrap_or_else(|_| {
                        error!("Actor failed to send shutdown response");
                    });
                    break;
                }
                Command::ReadEntryOptional { key, respond_to } => {
                    dispatch!(
                        self,
                        read_entry_optional(&key),
                        respond_to,
                        "Actor failed to read optional cache entry"
                    );
                }
                Command::ReadEntry { key, respond_to } => {
                    dispatch!(
                        self,
                        read_entry(&key),
                        respond_to,
                        "Actor failed to read cache entry"
                    );
                }
                Command::ReadOptional { key, respond_to } => {
                    dispatch!(
                        self,
                        read_optional(&key),
                        respond_to,
                        "Actor failed to read optional cache entry"
                    );
                }
                Command::Read { key, respond_to } => {
                    dispatch!(
                        self,
                        read(&key),
                        respond_to,
                        "Actor failed to read cache entry"
                    );
                }
                Command::Write {
                    key,
                    value,
                    is_dirty,
                    overwrite,
                    respond_to,
                } => {
                    dispatch!(
                        self,
                        write(key, value, is_dirty, overwrite),
                        respond_to,
                        "Actor failed to write cache entry"
                    );
                }
                Command::WriteIfAbsent {
                    key,
                    value,
                    is_dirty,
                    respond_to,
                } => {
                    dispatch!(
                        self,
                        write_if_absent(key, value, is_dirty),
                        respond_to,
                        "Actor failed to write_if_absent cache entry"
                    );
                }
                Command::Delete { key, respond_to } => {
                    dispatch!(
                        self,
                        delete(&key),
                        respond_to,
                        "Actor failed to delete cache entry"
                    );
                }
                Command::Prune { respond_to } => {
                    dispatch!(self, prune(), respond_to, "Actor failed to prune cache");
                }
                Command::Size { respond_to } => {
                    dispatch!(self, size(), respond_to, "Actor failed to get cache size");
                }
                Command::Entries { respond_to } => {
                    dispatch!(
                        self,
                        entries(),
                        respond_to,
                        "Actor failed to get cache entries"
                    );
                }
                Command::Values { respond_to } => {
                    dispatch!(
                        self,
                        values(),
                        respond_to,
                        "Actor failed to get cache values"
                    );
                }
                Command::EntryMap { respond_to } => {
                    dispatch!(
                        self,
                        entry_map(),
                        respond_to,
                        "Actor failed to get cache entry map"
                    );
                }
                Command::ValueMap { respond_to } => {
                    dispatch!(
                        self,
                        value_map(),
                        respond_to,
                        "Actor failed to get cache value map"
                    );
                }
                Command::FindEntriesWhere { filter, respond_to } => {
                    dispatch!(
                        self,
                        find_entries_where(filter),
                        respond_to,
                        "Actor failed to find all cache entries"
                    );
                }
                Command::FindWhere { filter, respond_to } => {
                    dispatch!(
                        self,
                        find_where(filter),
                        respond_to,
                        "Actor failed to find all cache entries"
                    );
                }
                Command::FindOneEntryOptional {
                    filter_name,
                    filter,
                    respond_to,
                } => {
                    dispatch!(
                        self,
                        find_one_entry_optional(filter_name, filter),
                        respond_to,
                        "Actor failed to find one cache entry"
                    );
                }
                Command::FindOneOptional {
                    filter_name,
                    filter,
                    respond_to,
                } => {
                    dispatch!(
                        self,
                        find_one_optional(filter_name, filter),
                        respond_to,
                        "Actor failed to find one cache entry"
                    );
                }
                Command::FindOneEntry {
                    filter_name,
                    filter,
                    respond_to,
                } => {
                    dispatch!(
                        self,
                        find_one_entry(filter_name, filter),
                        respond_to,
                        "Actor failed to find one cache entry"
                    );
                }
                Command::FindOne {
                    filter_name,
                    filter,
                    respond_to,
                } => {
                    dispatch!(
                        self,
                        find_one(filter_name, filter),
                        respond_to,
                        "Actor failed to find one cache entry"
                    );
                }
                Command::GetDirtyEntries { respond_to } => {
                    dispatch!(
                        self,
                        get_dirty_entries(),
                        respond_to,
                        "Actor failed to get dirty entries"
                    );
                }
            }
        }
    }
}
