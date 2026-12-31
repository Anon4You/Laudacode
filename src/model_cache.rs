//! Disk cache of provider `/models` responses so `/model` opens instantly.
//!
//! Entries are keyed by transport kind + base URL. Stale entries are still
//! shown immediately; the caller refreshes them in the background.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const TTL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    fetched: u64,
    models: Vec<String>,
}

fn cache_path() -> Option<PathBuf> {
    dirs::cache_dir().map(|d| d.join("laudacode").join("provider_models.json"))
}

fn key(kind: &str, base_url: &str) -> String {
    format!("{}|{}", kind, base_url.trim_end_matches('/'))
}

fn load_from(path: &Path) -> BTreeMap<String, Entry> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn is_fresh(fetched: u64, now: u64) -> bool {
    now.saturating_sub(fetched) < TTL.as_secs()
}

pub struct ModelCache {
    entries: BTreeMap<String, Entry>,
}

impl ModelCache {
    pub fn load() -> Self {
        let entries = cache_path()
            .map(|p| load_from(&p))
            .unwrap_or_default();
        Self { entries }
    }

    /// Cached models for one endpoint plus whether they are within TTL.
    pub fn get(&self, kind: &str, base_url: &str) -> Option<(Vec<String>, bool)> {
        let entry = self.entries.get(&key(kind, base_url))?;
        Some((entry.models.clone(), is_fresh(entry.fetched, now_secs())))
    }
}

static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Store a fresh model list for one endpoint, merging into what is on disk.
pub fn put(kind: &str, base_url: &str, models: &[String]) {
    let Some(path) = cache_path() else {
        return;
    };
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut entries = load_from(&path);
    entries.insert(
        key(kind, base_url),
        Entry {
            fetched: now_secs(),
            models: models.to_vec(),
        },
    );
    let Ok(bytes) = serde_json::to_vec(&entries) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = crate::fsutil::write_in(parent, &path, &bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_roundtrip_and_expire_after_ttl() {
        let path = std::env::temp_dir().join(format!("lc-mcache-{}.json", std::process::id()));
        let map = BTreeMap::from([(
            key("openai", "https://api.example/v1/"),
            Entry {
                fetched: 100,
                models: vec!["m1".into(), "m2".into()],
            },
        )]);
        std::fs::write(&path, serde_json::to_vec(&map).unwrap()).unwrap();
        let loaded = load_from(&path);
        let entry = loaded
            .get(&key("openai", "https://api.example/v1"))
            .expect("key ignores trailing slash");
        assert_eq!(entry.models, vec!["m1", "m2"]);
        assert!(is_fresh(entry.fetched, 100 + TTL.as_secs() - 1));
        assert!(!is_fresh(entry.fetched, 100 + TTL.as_secs()));
        let _ = std::fs::remove_file(&path);
    }
}
