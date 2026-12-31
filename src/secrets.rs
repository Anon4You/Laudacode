//! Encrypted at-rest store for provider API keys.
//!
//! Keys never live in `config.toml`. They are JSON-encoded and sealed with
//! AES-256-GCM into `secrets.enc` under the config directory, using a random
//! 256-bit key generated on first use in `secrets.key` (both 0600). This works
//! the same on Termux, Linux, macOS and Windows without a platform keychain.
//! Agent tools refuse to read these files and spawned shells do not inherit
//! credential environment variables.

use anyhow::{anyhow, bail, Context, Result};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::rand::{SecureRandom, SystemRandom};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const VAULT_FILE: &str = "secrets.enc";
const KEY_FILE: &str = "secrets.key";
const MAGIC: &[u8] = b"LCSEAL1\n";
const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;

fn vault_path() -> PathBuf {
    crate::config::Config::dir().join(VAULT_FILE)
}

fn key_path() -> PathBuf {
    crate::config::Config::dir().join(KEY_FILE)
}

fn stamp() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

/// Write a 0600 file atomically so a crash cannot truncate the vault/key.
fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).context("creating secret store directory")?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("secret");
    let tmp = parent.join(format!(".{name}.{}.{}.tmp", std::process::id(), stamp()));
    let result = (|| -> Result<()> {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts
            .open(&tmp)
            .with_context(|| format!("creating {}", tmp.display()))?;
        file.write_all(bytes)
            .with_context(|| format!("writing {}", tmp.display()))?;
        file.sync_all()
            .with_context(|| format!("syncing {}", tmp.display()))?;
        fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn load_key() -> Result<Vec<u8>> {
    let path = key_path();
    let bytes = fs::read(&path)
        .with_context(|| format!("reading secrets key {}", path.display()))?;
    if bytes.len() != KEY_LEN {
        bail!(
            "{} is corrupt (expected {KEY_LEN} bytes, found {})",
            path.display(),
            bytes.len()
        );
    }
    Ok(bytes)
}

fn load_or_create_key() -> Result<Vec<u8>> {
    if key_path().exists() {
        return load_key();
    }
    let mut key = vec![0u8; KEY_LEN];
    SystemRandom::new()
        .fill(&mut key)
        .map_err(|_| anyhow!("could not generate random vault key"))?;
    write_private(&key_path(), &key)?;
    Ok(key)
}

fn seal(key: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
    let unbound =
        UnboundKey::new(&AES_256_GCM, key).map_err(|_| anyhow!("invalid vault key length"))?;
    let sealing = LessSafeKey::new(unbound);
    let mut nonce_bytes = [0u8; NONCE_LEN];
    SystemRandom::new()
        .fill(&mut nonce_bytes)
        .map_err(|_| anyhow!("could not generate nonce"))?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut in_out = plaintext.to_vec();
    sealing
        .seal_in_place_append_tag(nonce, Aad::empty(), &mut in_out)
        .map_err(|_| anyhow!("encrypting secrets failed"))?;
    let mut out = Vec::with_capacity(MAGIC.len() + NONCE_LEN + in_out.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&in_out);
    Ok(out)
}

fn open(key: &[u8], raw: &[u8]) -> Result<Vec<u8>> {
    let rest = raw
        .strip_prefix(MAGIC)
        .ok_or_else(|| anyhow!("secrets store has an unknown format"))?;
    if rest.len() < NONCE_LEN {
        bail!("secrets store is truncated");
    }
    let (nonce_bytes, ciphertext) = rest.split_at(NONCE_LEN);
    let nonce_arr: [u8; NONCE_LEN] = nonce_bytes
        .try_into()
        .map_err(|_| anyhow!("secrets store nonce is malformed"))?;
    let unbound =
        UnboundKey::new(&AES_256_GCM, key).map_err(|_| anyhow!("invalid vault key length"))?;
    let opening = LessSafeKey::new(unbound);
    let mut in_out = ciphertext.to_vec();
    let plain = opening
        .open_in_place(
            Nonce::assume_unique_for_key(nonce_arr),
            Aad::empty(),
            &mut in_out,
        )
        .map_err(|_| anyhow!("secrets store could not be decrypted (wrong key or corrupt file)"))?;
    Ok(plain.to_vec())
}

/// Load every stored provider key. Missing vault means no stored keys.
pub fn load_all() -> Result<BTreeMap<String, String>> {
    let path = vault_path();
    if !path.exists() {
        return Ok(BTreeMap::new());
    }
    let raw = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let key = load_key()?;
    let plain = open(&key, &raw)?;
    serde_json::from_slice(&plain)
        .with_context(|| format!("parsing decrypted secrets from {}", path.display()))
}

/// Replace the stored key map (called on every config save).
pub fn sync(keys: &BTreeMap<String, String>) -> Result<()> {
    let vault = vault_path();
    let key_file = key_path();
    if keys.is_empty() {
        let _ = fs::remove_file(&vault);
        let _ = fs::remove_file(&key_file);
        return Ok(());
    }
    let key = load_or_create_key()?;
    let plaintext = serde_json::to_vec(keys).context("encoding API keys")?;
    let sealed = seal(&key, &plaintext)?;
    write_private(&vault, &sealed)
}

/// Merge legacy plaintext keys from an old config into the vault.
pub fn import(legacy: Vec<(String, String)>) -> Result<()> {
    let mut all = load_all()?;
    for (provider, key) in legacy {
        all.insert(provider, key);
    }
    sync(&all)
}

fn expand_tilde(path: &str) -> Option<PathBuf> {
    if path == "~" {
        return dirs::home_dir();
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return dirs::home_dir().map(|h| h.join(rest));
    }
    Some(PathBuf::from(path))
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            c => out.push(c.as_os_str()),
        }
    }
    out
}

fn is_protected_in(path: &Path, dir: &Path) -> bool {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_default()
            .join(path)
    };
    let absolute = normalize(&absolute);
    let Some(name) = absolute.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let protected_name = matches!(name, VAULT_FILE | KEY_FILE | "config.toml" | "config.json")
        || (name.starts_with(".secrets.") && name.ends_with(".tmp"))
        || (name.starts_with(".config.") && name.ends_with(".tmp"));
    if !protected_name {
        return false;
    }
    let parent = absolute.parent().unwrap_or_else(|| Path::new(""));
    let parent_real = fs::canonicalize(parent).unwrap_or_else(|_| normalize(parent));
    let dir_norm = normalize(dir);
    let dir_real = fs::canonicalize(&dir_norm).unwrap_or_else(|_| dir_norm.clone());
    parent_real == dir_real
}

/// True for the config/vault paths agent tools must not read or write.
pub fn is_protected_path(path: &str) -> bool {
    let Some(path) = expand_tilde(path) else {
        return false;
    };
    is_protected_in(&path, &crate::config::Config::dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_roundtrip_and_tamper_detection() {
        let key = vec![7u8; KEY_LEN];
        let sealed = seal(&key, b"hello secret").unwrap();
        assert!(!sealed.windows(12).any(|w| w == b"hello secret"));
        assert_eq!(open(&key, &sealed).unwrap(), b"hello secret");
        let mut tampered = sealed.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        assert!(open(&key, &tampered).is_err());
        assert!(open(&[8u8; KEY_LEN], &sealed).is_err());
    }

    #[test]
    fn protected_paths_match_config_dir_names_only() {
        let dir = std::env::temp_dir().join(format!("lc-secret-path-{}", std::process::id()));
        let protected = dir.join("secrets.enc");
        let key = dir.join("secrets.key");
        assert!(is_protected_in(&protected, &dir));
        assert!(is_protected_in(&key, &dir));
        assert!(is_protected_in(&dir.join("config.toml"), &dir));
        assert!(!is_protected_in(Path::new("/tmp/other/config.toml"), &dir));
        assert!(!is_protected_in(Path::new("/tmp/other/secrets.enc"), &dir));
    }
}
