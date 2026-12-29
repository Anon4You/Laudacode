//! Project-scoped persistent memory in `.laudacode/memory.json`.

use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::path::Path;

pub const MEMORY_PATH: &str = ".laudacode/memory.json";
pub const RULES_PATH: &str = ".laudacode/rules.md";
const MAX_ENTRY_BYTES: usize = 8 * 1024;

/// Set (`value = Some`) or delete (`None`) one key. Returns a short status
/// line. A malformed existing file is reported rather than clobbered.
pub fn update(cwd: &Path, key: &str, value: Option<&str>) -> Result<String> {
    let key = key.trim();
    if key.is_empty() {
        bail!("memory key must not be empty");
    }
    if key.len() > 128 {
        bail!("memory key is too long (max 128 bytes)");
    }
    if key.chars().any(|c| c.is_control()) {
        bail!("memory key must not contain control characters");
    }
    if let Some(v) = value {
        if v.len() > MAX_ENTRY_BYTES {
            bail!("memory value exceeds 8 KiB");
        }
    }
    let path = cwd.join(MEMORY_PATH);
    let mut map: BTreeMap<String, String> = match std::fs::read_to_string(&path) {
        Ok(raw) if !raw.trim().is_empty() => serde_json::from_str(&raw).with_context(|| {
            format!("{MEMORY_PATH} is not a JSON object of string values; refusing to overwrite")
        })?,
        _ => BTreeMap::new(),
    };
    let msg = match value {
        Some(v) => {
            map.insert(key.to_string(), v.to_string());
            format!("stored memory '{key}' ({} entries)", map.len())
        }
        None => {
            if map.remove(key).is_some() {
                format!("forgot memory '{key}' ({} entries)", map.len())
            } else {
                return Ok(format!("no memory entry '{key}' ({} entries)", map.len()));
            }
        }
    };
    let mut body = serde_json::to_string_pretty(&map)?;
    body.push('\n');
    crate::fsutil::write_in(cwd, &path, body.as_bytes())?;
    Ok(msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_update_delete_roundtrip_and_refuse_corrupt_file() {
        let dir = std::env::temp_dir().join(format!("lc-memory-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        update(&dir, "build.cmd", Some("cargo test")).unwrap();
        update(&dir, "framework", Some("none")).unwrap();
        update(&dir, "framework", Some("pure rust")).unwrap();
        let raw = std::fs::read_to_string(dir.join(MEMORY_PATH)).unwrap();
        let map: BTreeMap<String, String> = serde_json::from_str(&raw).unwrap();
        assert_eq!(map.get("build.cmd").unwrap(), "cargo test");
        assert_eq!(map.get("framework").unwrap(), "pure rust");

        let msg = update(&dir, "framework", None).unwrap();
        assert!(msg.contains("forgot"), "{msg}");
        let map: BTreeMap<String, String> = serde_json::from_str(
            &std::fs::read_to_string(dir.join(MEMORY_PATH)).unwrap(),
        )
        .unwrap();
        assert!(!map.contains_key("framework"));

        std::fs::write(dir.join(MEMORY_PATH), "not json").unwrap();
        assert!(update(&dir, "k", Some("v")).is_err());
        assert!(update(&dir, "  ", Some("v")).is_err());
        assert!(update(&dir, "k", Some(&"x".repeat(MAX_ENTRY_BYTES + 1))).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
