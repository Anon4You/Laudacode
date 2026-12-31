//! Supplemental model catalog from models.dev.
//!
//! Provider `/models` endpoints omit hidden, preview and aliased models
//! (`stealth/*`, free routers, …). models.dev tracks those for many providers,
//! so merge its ids with whatever the provider itself reports. Matching is by
//! provider name or API base URL — never by model name.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

const URL: &str = "https://models.dev/api.json";
const TTL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Default, Deserialize)]
pub struct Catalog {
    #[serde(flatten)]
    providers: BTreeMap<String, ProviderCatalog>,
}

#[derive(Debug, Default, Deserialize)]
struct ProviderCatalog {
    #[serde(default)]
    api: Option<String>,
    #[serde(default)]
    models: BTreeMap<String, serde_json::Value>,
}

impl Catalog {
    /// Model ids models.dev knows for this provider, matched by base URL first
    /// (a custom provider name can still point at a known API) and name second.
    pub fn models_for(&self, name: &str, base_url: &str) -> Vec<String> {
        let base = normalize_url(base_url);
        let by_url = (!base.is_empty())
            .then(|| {
                self.providers
                    .values()
                    .find(|p| p.api.as_deref().is_some_and(|u| normalize_url(u) == base))
            })
            .flatten();
        let provider = by_url.or_else(|| {
            self.providers
                .get(name)
                .or_else(|| {
                    self.providers
                        .iter()
                        .find(|(key, _)| key.eq_ignore_ascii_case(name))
                        .map(|(_, p)| p)
                })
        });
        provider
            .map(|p| p.models.keys().cloned().collect())
            .unwrap_or_default()
    }
}

fn normalize_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_ascii_lowercase()
}

static REFRESHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Load the catalog from cache instantly. A stale or missing cache is
/// refreshed on a detached thread so `/model` never waits on models.dev.
pub async fn load() -> Option<Catalog> {
    match read_cache() {
        Some((catalog, fresh)) => {
            if !fresh {
                refresh_in_background();
            }
            Some(catalog)
        }
        None => {
            refresh_in_background();
            None
        }
    }
}

fn refresh_in_background() {
    use std::sync::atomic::Ordering;
    if REFRESHING.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("models-catalog-refresh".into())
        .spawn(|| {
            struct Reset;
            impl Drop for Reset {
                fn drop(&mut self) {
                    REFRESHING.store(false, Ordering::Release);
                }
            }
            let _reset = Reset;
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            if let Some((bytes, _)) = rt.block_on(fetch()) {
                write_cache(&bytes);
            }
        });
    if spawned.is_err() {
        REFRESHING.store(false, Ordering::Release);
    }
}

async fn fetch() -> Option<(Vec<u8>, Catalog)> {
    let client = crate::api::build_web_client(Duration::from_secs(10), Duration::from_secs(20))
        .ok()?;
    let resp = client.get(URL).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?.to_vec();
    let catalog = serde_json::from_slice(&bytes).ok()?;
    Some((bytes, catalog))
}

fn cache_path() -> Option<PathBuf> {
    dirs::cache_dir().map(|d| d.join("laudacode").join("models.json"))
}

fn read_cache() -> Option<(Catalog, bool)> {
    let path = cache_path()?;
    let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
    let bytes = std::fs::read(&path).ok()?;
    let catalog = serde_json::from_slice(&bytes).ok()?;
    let fresh = SystemTime::now()
        .duration_since(modified)
        .map(|age| age < TTL)
        .unwrap_or(false);
    Some((catalog, fresh))
}

fn write_cache(bytes: &[u8]) {
    let Some(path) = cache_path() else {
        return;
    };
    let Some(parent) = path.parent() else {
        return;
    };
    let _ = crate::fsutil::write_in(parent, &path, bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Catalog {
        serde_json::from_str(
            r#"{
                "openrouter": {
                    "api": "https://openrouter.ai/api/v1",
                    "models": {"free/model": {}, "other/model": {}}
                },
                "ollama-cloud": {
                    "api": "https://ollama.com/v1",
                    "models": {"cloud-model": {}}
                },
                "named": {
                    "models": {"named-model": {}}
                }
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn matches_by_base_url_even_with_a_different_provider_name() {
        let c = catalog();
        let mut got = c.models_for("custom", "https://openrouter.ai/api/v1/");
        got.sort();
        assert_eq!(got, vec!["free/model", "other/model"]);
    }

    #[test]
    fn matches_by_name_when_the_catalog_has_no_api_url() {
        let c = catalog();
        assert_eq!(c.models_for("named", "https://example.test/v1"), vec!["named-model"]);
    }

    #[test]
    fn unknown_providers_yield_nothing() {
        let c = catalog();
        assert!(c.models_for("unknown", "https://example.test/v1").is_empty());
    }

    #[tokio::test]
    #[ignore = "requires network"]
    async fn live_catalog_loads_and_matches_a_provider() {
        let c = load().await.expect("models.dev catalog");
        let models = c.models_for("openrouter", "https://openrouter.ai/api/v1");
        assert!(models.len() > 100, "got {} models", models.len());
    }
}
