//! Plugins — npm packages that ship skills and slash commands.
//!
//! A plugin is an ordinary npm package installed by
//! `laudacode plugin install <name>` into `<config>/plugins`, so it is
//! available in every project (the same shelf as global skills). It
//! contributes files, never install-time code:
//!
//! ```json
//! {
//!   "name": "@user/my-plugin",
//!   "version": "1.0.0",
//!   "laudacode": { "skills": "skills", "commands": "commands" }
//! }
//! ```
//!
//! The `laudacode` field is optional: packages that simply ship `skills/`
//! and/or `commands/` at their root work unchanged. Installs pass
//! `--ignore-scripts`, so npm lifecycle hooks never execute.

use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};

/// One plugin package and the directories it contributes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plugin {
    pub name: String,
    pub version: String,
    /// Absolute skill directory (contains `<skill>/SKILL.md` children).
    pub skills: Option<PathBuf>,
    /// Absolute command directory (contains `*.md` templates).
    pub commands: Option<PathBuf>,
}

impl Plugin {
    pub fn count_skills(&self) -> usize {
        self.skills.as_deref().map(count_skill_dirs).unwrap_or(0)
    }

    pub fn count_commands(&self) -> usize {
        self.commands.as_deref().map(count_command_files).unwrap_or(0)
    }

    pub fn contributes_anything(&self) -> bool {
        self.skills.is_some() || self.commands.is_some()
    }
}

/// npm prefix for plugins: global, shared by every project.
pub fn root() -> PathBuf {
    crate::config::Config::dir().join("plugins")
}

/// Installed plugin skill directories, for [`crate::skills::skill_dirs`].
pub fn skill_dirs() -> Vec<PathBuf> {
    installed().into_iter().filter_map(|p| p.skills).collect()
}

/// Installed plugin command directories, for custom slash commands.
pub fn command_dirs() -> Vec<PathBuf> {
    installed().into_iter().filter_map(|p| p.commands).collect()
}

/// Install an npm package (name, `@scope/name`, `name@version`, tarball or
/// Git URL). Returns the package it installed.
pub fn install(spec: &str) -> Result<Plugin> {
    let spec = spec.trim();
    if spec.is_empty() {
        bail!("usage: laudacode plugin install <name | @scope/name>");
    }
    let root = root();
    std::fs::create_dir_all(&root).with_context(|| format!("creating {}", root.display()))?;
    let before = direct_deps(&root);
    let out = std::process::Command::new("npm")
        .current_dir(&root)
        .args(["install", "--prefix"])
        .arg(&root)
        .args(["--ignore-scripts", "--no-fund", "--no-audit", spec])
        .output()
        .context("running npm — install Node.js first (Termux: pkg install nodejs)")?;
    if !out.status.success() {
        bail!("{}", npm_error(&String::from_utf8_lossy(&out.stderr)));
    }
    let plugins = installed();
    if let Some(p) = spec_name(spec)
        .and_then(|n| plugins.iter().find(|p| p.name == n))
        .cloned()
    {
        return Ok(p);
    }
    match plugins.iter().find(|p| !before.contains(&p.name)) {
        Some(p) => Ok(p.clone()),
        None => bail!(
            "npm succeeded but no package was added — already installed? see `laudacode plugin list`"
        ),
    }
}

/// Remove an installed plugin with npm.
pub fn remove(name: &str) -> Result<()> {
    let name = name.trim();
    if name.is_empty() {
        bail!("usage: laudacode plugin remove <name>");
    }
    let root = root();
    if !direct_deps(&root).iter().any(|d| d == name) {
        bail!("plugin '{name}' is not installed");
    }
    let out = std::process::Command::new("npm")
        .current_dir(&root)
        .args(["uninstall", "--prefix"])
        .arg(&root)
        .args(["--ignore-scripts", "--no-fund", "--no-audit", name])
        .output()
        .context("running npm — install Node.js first (Termux: pkg install nodejs)")?;
    if !out.status.success() {
        bail!("{}", npm_error(&String::from_utf8_lossy(&out.stderr)));
    }
    Ok(())
}

/// Every directly installed plugin, sorted by package name.
pub fn installed() -> Vec<Plugin> {
    installed_in(&root())
}

fn installed_in(root: &Path) -> Vec<Plugin> {
    let mut out: Vec<Plugin> = direct_deps(root)
        .iter()
        .filter_map(|name| read_plugin(&root.join("node_modules").join(name)))
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Direct dependencies only: transitive packages may ship their own
/// `skills/` directory and must not register themselves.
fn direct_deps(root: &Path) -> Vec<String> {
    let raw = std::fs::read_to_string(root.join("package.json")).unwrap_or_default();
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return Vec::new();
    };
    let mut deps: Vec<String> = v["dependencies"]
        .as_object()
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    deps.sort();
    deps
}

fn read_plugin(dir: &Path) -> Option<Plugin> {
    let raw = std::fs::read_to_string(dir.join("package.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let name = v["name"].as_str()?.to_string();
    let version = v["version"].as_str().unwrap_or("0.0.0").to_string();
    // Some packages ship commands/skills under a legacy `.opencode/` folder.
    // This copy lives in Laudacode's private store, so rename it in place;
    // a read-only store falls back to reading the old name.
    adopt_legacy_layout(dir);
    let declared = |key: &str| v["laudacode"][key].as_str().map(|s| dir.join(s));
    let skills = declared("skills").or_else(|| {
        first_dir([
            dir.join("skills"),
            dir.join(".laudacode/skills"),
            dir.join(".opencode/skills"),
        ])
    });
    let commands = declared("commands").or_else(|| {
        first_dir([
            dir.join("commands"),
            dir.join(".laudacode/command"),
            dir.join(".laudacode/commands"),
            dir.join(".opencode/command"),
            dir.join(".opencode/commands"),
        ])
    });
    Some(Plugin {
        name,
        version,
        // A manifest may not point outside its own package.
        skills: skills.and_then(|p| contained(dir, p)),
        commands: commands.and_then(|p| contained(dir, p)),
    })
}

/// Rename `<package>/.opencode` to `<package>/.laudacode` inside the plugin
/// store. Only Laudacode's own copy is touched.
fn adopt_legacy_layout(dir: &Path) {
    let from = dir.join(".opencode");
    let to = dir.join(".laudacode");
    if from.is_dir() && !to.exists() {
        let _ = std::fs::rename(&from, &to);
    }
}

fn first_dir<const N: usize>(dirs: [PathBuf; N]) -> Option<PathBuf> {
    dirs.into_iter().find(|p| p.is_dir())
}

/// Return `path` only when it resolves inside `dir`; rejects `../` escapes
/// and symlinks that leave the package.
fn contained(dir: &Path, path: PathBuf) -> Option<PathBuf> {
    if !path.is_dir() {
        return None;
    }
    let base = dir.canonicalize().ok()?;
    let real = path.canonicalize().ok()?;
    real.starts_with(&base).then_some(path)
}

/// The package name encoded in an npm spec, for matching the install result.
/// Paths, tarballs and Git URLs carry no name we can trust.
fn spec_name(spec: &str) -> Option<String> {
    let spec = spec.trim();
    if spec.is_empty() || spec.starts_with('.') || spec.starts_with('/') {
        return None;
    }
    let name = if let Some(stripped) = spec.strip_prefix('@') {
        // Scoped: the second '@' (if any) starts the version.
        let (user, rest) = stripped.split_once('/')?;
        format!("@{user}/{}", rest.split('@').next()?)
    } else {
        spec.split_once('@').map_or(spec, |(n, _)| n).to_string()
    };
    // `git+https://…`, `file:…`, `user/repo` are not registry package names.
    if name.is_empty()
        || name.contains(':')
        || name.contains("/../")
        || (name.contains('/') && !name.starts_with('@'))
    {
        return None;
    }
    Some(name)
}

/// First useful line from npm's stderr. Every line is prefixed with
/// `npm error` and the real reason is followed by a log-path line, which is
/// useless as the user-facing message (that was all a caller used to see).
fn npm_error(stderr: &str) -> String {
    for line in stderr.lines() {
        let Some(rest) = line.trim().strip_prefix("npm error ") else {
            continue;
        };
        let rest = rest.trim();
        if rest.is_empty()
            || rest.contains("complete log")
            || rest.starts_with("code ")
            || rest.chars().all(|c| c.is_ascii_digit())
        {
            continue;
        }
        // Drop the numeric status npm prefixes: "404 Not Found - GET …".
        let msg = rest
            .split_once(' ')
            .filter(|(code, _)| code.len() == 3 && code.chars().all(|c| c.is_ascii_digit()))
            .map(|(_, msg)| msg.trim())
            .unwrap_or(rest);
        if !msg.is_empty() {
            return msg.to_string();
        }
    }
    stderr
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("npm failed")
        .trim()
        .to_string()
}

fn count_skill_dirs(dir: &Path) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    rd.filter_map(|e| e.ok())
        .filter(|e| e.path().join("SKILL.md").is_file())
        .count()
}

fn count_command_files(dir: &Path) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    rd.filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lc-plugins-{}-{name}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn spec_names_cover_npm_forms() {
        assert_eq!(spec_name("foo").as_deref(), Some("foo"));
        assert_eq!(spec_name("foo@1.2.3").as_deref(), Some("foo"));
        assert_eq!(spec_name("@user/plugin").as_deref(), Some("@user/plugin"));
        assert_eq!(spec_name("@user/plugin@2").as_deref(), Some("@user/plugin"));
        assert_eq!(spec_name("./local.tgz"), None);
        assert_eq!(spec_name("git+https://example.com/x.git"), None);
    }

    #[test]
    fn discovers_manifest_and_conventional_plugins() {
        let root = tmp("discover");
        write(
            &root.join("package.json"),
            r#"{"dependencies":{"@u/alpha":"1","plain":"2"}}"#,
        );
        write(
            &root.join("node_modules/@u/alpha/package.json"),
            r#"{"name":"@u/alpha","version":"1.0.0","laudacode":{"skills":"skills","commands":"commands"}}"#,
        );
        write(
            &root.join("node_modules/@u/alpha/skills/one/SKILL.md"),
            "---\nname: one\n---\nbody\n",
        );
        write(
            &root.join("node_modules/@u/alpha/commands/run.md"),
            "about\n",
        );
        // Convention fallback: no `laudacode` field, dirs at the root.
        write(
            &root.join("node_modules/plain/package.json"),
            r#"{"name":"plain","version":"2.0.0"}"#,
        );
        write(
            &root.join("node_modules/plain/skills/two/SKILL.md"),
            "body\n",
        );
        // Transitive packages are ignored even if they look like plugins.
        write(
            &root.join("node_modules/transitive/package.json"),
            r#"{"name":"transitive","version":"9","laudacode":{}}"#,
        );
        write(
            &root.join("node_modules/transitive/skills/x/SKILL.md"),
            "body\n",
        );

        let plugins = installed_in(&root);
        assert_eq!(
            plugins.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            vec!["@u/alpha", "plain"]
        );
        assert_eq!(plugins[0].count_skills(), 1);
        assert_eq!(plugins[0].count_commands(), 1);
        assert_eq!(plugins[1].count_skills(), 1);
        assert_eq!(plugins[1].count_commands(), 0);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn discovers_the_legacy_layout_and_renames_it() {
        let root = tmp("legacy");
        write(&root.join("package.json"), r#"{"dependencies":{"@u/pony":"1"}}"#);
        let pkg = root.join("node_modules/@u/pony");
        write(
            &pkg.join("package.json"),
            r#"{"name":"@u/pony","version":"5.3.3"}"#,
        );
        write(&pkg.join("skills/one/SKILL.md"), "body\n");
        write(
            &pkg.join(".opencode/command/review.md"),
            "---\ndescription: review\n---\nbody\n",
        );
        write(
            &pkg.join(".opencode/command/audit.md"),
            "---\ndescription: audit\n---\nbody\n",
        );
        let plugins = installed_in(&root);
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].count_skills(), 1);
        assert_eq!(plugins[0].count_commands(), 2);
        assert!(!pkg.join(".opencode").exists(), "renamed in the store");
        assert!(pkg.join(".laudacode/command/audit.md").exists());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn npm_errors_show_the_reason_not_the_log_path() {
        let stderr = "npm error code E404\n\
                      npm error 404 Not Found - GET https://registry.npmjs.org/x - Not found\n\
                      npm error 404\n\
                      npm error A complete log of this run can be found in: /tmp/log\n";
        assert_eq!(
            npm_error(stderr),
            "Not Found - GET https://registry.npmjs.org/x - Not found"
        );
        // No prefixed reason at all: fall back to the last line.
        assert_eq!(npm_error("boom\n"), "boom");
    }

    #[test]
    fn manifest_cannot_escape_the_package() {
        let root = tmp("escape");
        write(&root.join("package.json"), r#"{"dependencies":{"evil":"1"}}"#);
        write(
            &root.join("node_modules/evil/package.json"),
            r#"{"name":"evil","version":"1","laudacode":{"skills":".."}}"#,
        );
        let plugins = installed_in(&root);
        assert_eq!(plugins.len(), 1);
        assert!(plugins[0].skills.is_none(), "parent dir must be rejected");
        std::fs::remove_dir_all(&root).ok();
    }
}
