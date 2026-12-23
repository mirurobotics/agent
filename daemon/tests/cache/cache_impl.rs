// internal crates
use crate::cache::harnesses::PRUNE_CAPACITY;
use crate::test_utils::filesys::dirs::TempDir;
use miru_daemon::cache::{cache_impl::CacheImpl, CacheEntry, CacheErr};
use miru_daemon::filesys::Overwrite;

// external crates
use chrono::Utc;

#[macro_export]
macro_rules! cache_impl_tests {
    ($spawn_cache:expr, $spawn_cache_with_capacity:expr) => {
        $crate::cache::harnesses::cache_suite_emit! {
            cache_impl,
            size {
                size => size_impl($spawn_cache()),
            },
            entry_map {
                entry_map => entry_map_impl($spawn_cache()),
            },
            value_map {
                value_map => value_map_impl($spawn_cache()),
            },
            entries {
                entries => entries_impl($spawn_cache()),
            },
            values {
                values => values_impl($spawn_cache()),
            },
            read_entry_optional {
                doesnt_exist => doesnt_exist_impl($spawn_cache()),
                exists => exists_impl($spawn_cache()),
            },
            read_entry {
                doesnt_exist => doesnt_exist_impl($spawn_cache()),
                exists => exists_impl($spawn_cache()),
            },
            read_optional {
                doesnt_exist => doesnt_exist_impl($spawn_cache()),
                exists => exists_impl($spawn_cache()),
            },
            read {
                doesnt_exist => doesnt_exist_impl($spawn_cache()),
                exists => exists_impl($spawn_cache()),
            },
            write {
                absent_overwrite_false => absent_overwrite_false_impl($spawn_cache()),
                absent_overwrite_true => absent_overwrite_true_impl($spawn_cache()),
                exists_overwrite_false => exists_overwrite_false_impl($spawn_cache()),
                exists_overwrite_true => exists_overwrite_true_impl($spawn_cache()),
                trigger_prune => trigger_prune_impl(
                    $spawn_cache_with_capacity($crate::cache::harnesses::PRUNE_CAPACITY)
                ),
            },
            write_if_absent {
                inserts_when_absent => inserts_when_absent_impl($spawn_cache()),
                noop_when_present => noop_when_present_impl($spawn_cache()),
            },
            delete {
                doesnt_exist => doesnt_exist_impl($spawn_cache()),
                exists => exists_impl($spawn_cache()),
            },
            prune {
                empty_cache => empty_cache_impl(
                    $spawn_cache_with_capacity($crate::cache::harnesses::PRUNE_CAPACITY)
                ),
                cache_equal_to_max_size => cache_equal_to_max_size_impl(
                    $spawn_cache_with_capacity($crate::cache::harnesses::PRUNE_CAPACITY)
                ),
                remove_oldest_entries => remove_oldest_entries_impl(
                    $spawn_cache_with_capacity($crate::cache::harnesses::PRUNE_CAPACITY)
                ),
            },
            find_entries_where {
                find_entries_where => find_entries_where_impl($spawn_cache()),
            },
            find_where {
                find_where => find_where_impl($spawn_cache()),
            },
            find_one_entry_optional {
                find_one_entry_optional => find_one_entry_optional_impl($spawn_cache()),
            },
            find_one_optional {
                find_one_optional => find_one_optional_impl($spawn_cache()),
            },
            find_one_entry {
                find_one_entry => find_one_entry_impl($spawn_cache()),
            },
            find_one {
                find_one => find_one_impl($spawn_cache()),
            },
            get_dirty_entries {
                get_dirty_entries => get_dirty_entries_impl($spawn_cache()),
            },
        }
    };
}

pub mod size;

pub mod entry_map;

pub mod value_map;

pub mod entries;

pub mod values;

pub mod read_entry_optional;

pub mod read_entry {
    use super::*;

    pub async fn doesnt_exist_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        assert!(matches!(
            cache
                .read_entry(&"1234567890".to_string())
                .await
                .unwrap_err(),
            CacheErr::CacheElementNotFound { .. }
        ));
    }

    pub async fn exists_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        let key = "key".to_string();
        let value = "value".to_string();
        let before_write = Utc::now();
        cache
            .write(key.clone(), value.clone(), |_, _| false, Overwrite::Deny)
            .await
            .unwrap();

        let before_read = Utc::now();
        let read_entry = cache.read_entry(&key).await.unwrap();

        assert!(read_entry.created_at > before_write);
        assert!(read_entry.last_accessed > read_entry.created_at);
        assert!(read_entry.last_accessed > before_read);

        let expected_entry = CacheEntry {
            key,
            value,
            created_at: read_entry.created_at,
            last_accessed: read_entry.last_accessed,
            is_dirty: false,
        };
        assert_eq!(read_entry, expected_entry);
    }
}

pub mod read_optional {
    use super::*;

    pub async fn doesnt_exist_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        let key = "1234567890".to_string();
        let read_value = cache.read_optional(&key).await.unwrap();
        assert_eq!(read_value, None);
    }

    pub async fn exists_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        let key = "1234567890".to_string();
        let value = "value".to_string();
        cache
            .write(key.clone(), value.clone(), |_, _| true, Overwrite::Deny)
            .await
            .unwrap();
        let before_read = Utc::now();
        let read_value = cache.read_optional(&key).await.unwrap().unwrap();
        assert_eq!(read_value, value);

        let after_read = Utc::now();
        let entries = cache.entry_map().await.unwrap();
        let entry = entries.get(&key).unwrap();
        assert!(entry.last_accessed > before_read);
        assert!(entry.last_accessed < after_read);
    }
}

pub mod read {
    use super::*;

    pub async fn doesnt_exist_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        assert!(matches!(
            cache.read(&"1234567890".to_string()).await.unwrap_err(),
            CacheErr::CacheElementNotFound { .. }
        ));
    }

    pub async fn exists_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        let key = "1234567890".to_string();
        let value = "value".to_string();
        cache
            .write(key.clone(), value.clone(), |_, _| true, Overwrite::Deny)
            .await
            .unwrap();

        let before_read = Utc::now();
        let read_value = cache.read(&key).await.unwrap();
        assert_eq!(read_value, value);

        let after_read = Utc::now();
        let entries = cache.entry_map().await.unwrap();
        assert!(entries.get(&key).unwrap().last_accessed > before_read);
        assert!(entries.get(&key).unwrap().last_accessed < after_read);
    }
}

pub mod write {
    use super::*;

    pub async fn absent_overwrite_false_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        let before_write = Utc::now();
        let key = "1234567890".to_string();
        let value = "value".to_string();
        cache
            .write(key.clone(), value.clone(), |_, _| false, Overwrite::Deny)
            .await
            .unwrap();

        let entries = cache.entry_map().await.unwrap();
        let read_entry = entries.get(&key).unwrap();
        assert_eq!(read_entry.value, value);

        assert!(!read_entry.is_dirty);

        assert!(read_entry.created_at > before_write);
        assert_eq!(read_entry.last_accessed, read_entry.created_at);
    }

    pub async fn absent_overwrite_true_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        let key = "1234567890".to_string();
        let value = "value".to_string();
        let before_write = Utc::now();
        cache
            .write(key.clone(), value.clone(), |_, _| true, Overwrite::Allow)
            .await
            .unwrap();

        let entries = cache.entry_map().await.unwrap();
        let read_entry = entries.get(&key).unwrap();
        assert_eq!(read_entry.value, value);

        assert!(read_entry.is_dirty);

        assert!(read_entry.created_at > before_write);
        assert_eq!(read_entry.last_accessed, read_entry.created_at);
    }

    pub async fn exists_overwrite_false_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        let key = "1234567890".to_string();
        let value = "value".to_string();
        cache
            .write(key.clone(), value.clone(), |_, _| true, Overwrite::Deny)
            .await
            .unwrap();

        assert!(matches!(
            cache
                .write(key.clone(), value.clone(), |_, _| true, Overwrite::Deny)
                .await
                .unwrap_err(),
            CacheErr::CannotOverwriteCacheElement { .. }
        ));
    }

    pub async fn exists_overwrite_true_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        let key = "1234567890".to_string();
        let value = "value".to_string();
        let before_creation = Utc::now();
        cache
            .write(key.clone(), value.clone(), |_, _| true, Overwrite::Deny)
            .await
            .unwrap();

        cache
            .write(key.clone(), value.clone(), |_, _| false, Overwrite::Allow)
            .await
            .unwrap();

        let entries = cache.entry_map().await.unwrap();
        let read_entry = entries.get(&key).unwrap();
        assert_eq!(read_entry.value, value);

        assert!(!read_entry.is_dirty);

        assert!(read_entry.created_at > before_creation);
        assert!(read_entry.last_accessed > read_entry.created_at);
    }

    pub async fn trigger_prune_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        for i in 0..=PRUNE_CAPACITY {
            let key = format!("key{i}");
            let value = format!("value{i}");
            cache
                .write(key, value, |_, _| true, Overwrite::Deny)
                .await
                .unwrap();
        }

        for i in PRUNE_CAPACITY + 1..2 * PRUNE_CAPACITY {
            let key = format!("key{i}");
            let value = format!("value{i}");
            cache
                .write(key, value, |_, _| true, Overwrite::Deny)
                .await
                .unwrap();
            assert_eq!(cache.size().await.unwrap(), PRUNE_CAPACITY + 1);
        }
    }
}

pub mod write_if_absent {
    use super::*;

    pub async fn inserts_when_absent_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        let key = "key1".to_string();
        let value = "value1".to_string();
        cache
            .write_if_absent(key.clone(), value.clone(), |_, _| false)
            .await
            .unwrap();

        let entries = cache.entry_map().await.unwrap();
        let entry = entries.get(&key).unwrap();
        assert_eq!(entry.value, value);
    }

    pub async fn noop_when_present_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        let key = "key1".to_string();
        cache
            .write(
                key.clone(),
                "original".to_string(),
                |_, _| false,
                Overwrite::Allow,
            )
            .await
            .unwrap();

        cache
            .write_if_absent(key.clone(), "replacement".to_string(), |_, _| false)
            .await
            .unwrap();

        let entries = cache.entry_map().await.unwrap();
        let entry = entries.get(&key).unwrap();
        assert_eq!(entry.value, "original");
    }
}

pub mod delete {
    use super::*;

    pub async fn doesnt_exist_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        let key = "1234567890".to_string();
        cache.delete(&key).await.unwrap();
    }

    pub async fn exists_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        let key = "1234567890".to_string();
        let value = "value".to_string();
        cache
            .write(key.clone(), value.clone(), |_, _| false, Overwrite::Deny)
            .await
            .unwrap();

        cache.delete(&key).await.unwrap();

        assert!(matches!(
            cache.read(&key).await.unwrap_err(),
            CacheErr::CacheElementNotFound { .. }
        ));
    }
}

pub mod prune {
    use super::*;

    pub async fn empty_cache_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        cache.prune().await.unwrap();
    }

    pub async fn cache_equal_to_max_size_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        for i in 0..PRUNE_CAPACITY {
            let key = format!("key{i}");
            let value = format!("value{i}");
            cache
                .write(key, value, |_, _| true, Overwrite::Deny)
                .await
                .unwrap();
        }

        cache.prune().await.unwrap();

        for i in 0..PRUNE_CAPACITY {
            let key = format!("key{i}");
            let value = cache.read(&key).await.unwrap();
            assert_eq!(value, format!("value{i}"));
        }
    }

    pub async fn remove_oldest_entries_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        for i in 0..2 * PRUNE_CAPACITY {
            let key = format!("key{i}");
            let value = format!("value{i}");
            cache
                .write(key, value, |_, _| true, Overwrite::Deny)
                .await
                .unwrap();
        }

        cache.prune().await.unwrap();

        for i in 0..PRUNE_CAPACITY {
            let key = format!("key{i}");
            cache.read(&key).await.unwrap_err();
        }

        for i in PRUNE_CAPACITY..2 * PRUNE_CAPACITY {
            let key = format!("key{i}");
            let value = cache.read(&key).await.unwrap();
            assert_eq!(value, format!("value{i}"));
        }
    }
}

pub mod find_entries_where {
    use super::*;

    pub async fn find_entries_where_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        for i in 0..10 {
            let key = format!("key{i}");
            let value = format!("value{i}");
            cache
                .write(key, value, |_, _| true, Overwrite::Deny)
                .await
                .unwrap();
        }

        let after_write = Utc::now();

        let found = cache
            .find_entries_where(|entry| entry.key == "key10")
            .await
            .unwrap();
        assert!(found.is_empty());

        let found = cache
            .find_entries_where(|entry| entry.key == "key5")
            .await
            .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].key, "key5");

        assert!(found[0].last_accessed > after_write);

        let found = cache
            .find_entries_where(|entry| entry.key != "key5")
            .await
            .unwrap();
        assert_eq!(found.len(), 9);
    }
}

pub mod find_where {
    use super::*;

    pub async fn find_where_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        for i in 0..10 {
            let key = format!("key{i}");
            let value = format!("value{i}");
            cache
                .write(key, value, |_, _| true, Overwrite::Deny)
                .await
                .unwrap();
        }

        let after_write = Utc::now();

        let found = cache.find_where(|value| value == "value10").await.unwrap();
        assert!(found.is_empty());

        let found = cache.find_where(|value| value == "value5").await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0], "value5");

        let entries = cache.entry_map().await.unwrap();
        assert!(entries.get("key5").unwrap().last_accessed > after_write);

        let found = cache.find_where(|value| value != "value5").await.unwrap();
        assert_eq!(found.len(), 9);
    }
}

pub mod find_one_entry_optional {
    use super::*;

    pub async fn find_one_entry_optional_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        for i in 0..10 {
            let key = format!("key{i}");
            let value = format!("value{i}");
            cache
                .write(key, value, |_, _| true, Overwrite::Deny)
                .await
                .unwrap();
        }

        let after_write = Utc::now();

        let found = cache
            .find_one_entry_optional("key10", |entry| entry.key == "key10")
            .await
            .unwrap();
        assert!(found.is_none());

        let found = cache
            .find_one_entry_optional("key5", |entry| entry.key == "key5")
            .await
            .unwrap();
        assert!(found.is_some());
        assert_eq!(found.clone().unwrap().key, "key5");

        assert!(found.unwrap().last_accessed > after_write);

        let err = cache
            .find_one_entry_optional("not key5", |entry| entry.key != "key5")
            .await
            .unwrap_err();
        assert!(matches!(err, CacheErr::FoundTooManyCacheElements { .. }));
    }
}

pub mod find_one_optional {
    use super::*;

    pub async fn find_one_optional_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        for i in 0..10 {
            let key = format!("key{i}");
            let value = format!("value{i}");
            cache
                .write(key, value, |_, _| true, Overwrite::Deny)
                .await
                .unwrap();
        }

        let after_write = Utc::now();

        let found = cache
            .find_one_optional("value10", |value| value == "value10")
            .await
            .unwrap();
        assert!(found.is_none());

        let found = cache
            .find_one_optional("value5", |value| value == "value5")
            .await
            .unwrap();
        assert!(found.is_some());
        assert_eq!(found.unwrap(), "value5");

        let entries = cache.entry_map().await.unwrap();
        assert!(entries.get("key5").unwrap().last_accessed > after_write);

        let err = cache
            .find_one_optional("not value5", |value| value != "value5")
            .await
            .unwrap_err();
        assert!(matches!(err, CacheErr::FoundTooManyCacheElements { .. }));
    }
}

pub mod find_one_entry {
    use super::*;

    pub async fn find_one_entry_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        for i in 0..10 {
            let key = format!("key{i}");
            let value = format!("value{i}");
            cache
                .write(key, value, |_, _| true, Overwrite::Deny)
                .await
                .unwrap();
        }

        let after_write = Utc::now();

        let error = cache
            .find_one_entry("key10", |entry| entry.key == "key10")
            .await
            .unwrap_err();
        assert!(matches!(error, CacheErr::CacheElementNotFound { .. }));

        let found = cache
            .find_one_entry("key5", |entry| entry.key == "key5")
            .await
            .unwrap();
        assert_eq!(found.key, "key5");

        assert!(found.last_accessed > after_write);

        let err = cache
            .find_one_entry("not key5", |entry| entry.key != "key5")
            .await
            .unwrap_err();
        assert!(matches!(err, CacheErr::FoundTooManyCacheElements { .. }));
    }
}

pub mod find_one {
    use super::*;

    pub async fn find_one_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        for i in 0..10 {
            let key = format!("key{i}");
            let value = format!("value{i}");
            cache
                .write(key, value, |_, _| true, Overwrite::Deny)
                .await
                .unwrap();
        }

        let after_write = Utc::now();

        let error = cache
            .find_one("value10", |value| value == "value10")
            .await
            .unwrap_err();
        assert!(matches!(error, CacheErr::CacheElementNotFound { .. }));

        let found = cache
            .find_one("value5", |value| value == "value5")
            .await
            .unwrap();
        assert_eq!(found, "value5");

        let entries = cache.entry_map().await.unwrap();
        assert!(entries.get("key5").unwrap().last_accessed > after_write);

        let err = cache
            .find_one("not value5", |value| value != "value5")
            .await
            .unwrap_err();
        assert!(matches!(err, CacheErr::FoundTooManyCacheElements { .. }));
    }
}

pub mod get_dirty_entries {
    use super::*;

    pub async fn get_dirty_entries_impl<ImplT>((_tmp, mut cache): (TempDir, ImplT))
    where
        ImplT: CacheImpl<String, String>,
    {
        for i in 0..10 {
            let key = format!("key{i}");
            let value = format!("value{i}");
            cache
                .write(key, value, |_, _| true, Overwrite::Deny)
                .await
                .unwrap();
        }

        let dirty_entries = cache.get_dirty_entries().await.unwrap();
        assert_eq!(dirty_entries.len(), 10);

        for i in 10..20 {
            let key = format!("key{i}");
            let value = format!("value{i}");
            cache
                .write(key, value, |_, _| false, Overwrite::Deny)
                .await
                .unwrap();
        }

        let dirty_entries = cache.get_dirty_entries().await.unwrap();
        assert_eq!(dirty_entries.len(), 10);
    }
}
