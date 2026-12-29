//! Startup folder-trust gate.
//!
//! Running an agent in a home directory, a system/config directory, or a
//! folder that is not a project means the model can read, edit and execute
//! arbitrary files there. The first visit asks once and stores the answer in
//! `Config::trusted_folders`; later runs in the same folder skip the dialog.

use crate::config::Config;
use anyhow::Result;
use std::path::{Path, PathBuf};

/// Files/directories that mark a folder as an intentional project. A marker in
/// the current folder is enough; below one, only a VCS root counts so a stray
/// manifest in `$HOME` does not blanket-trust every subfolder.
const PROJECT_MARKERS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "AGENTS.md",
    "CLAUDE.md",
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "setup.py",
    "go.mod",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "Makefile",
    "CMakeLists.txt",
    "composer.json",
    "Gemfile",
    "mix.exs",
    "pubspec.yaml",
    "deno.json",
    "tsconfig.json",
    "build.zig",
    "dune-project",
    "stack.yaml",
];

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn home_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|p| canonical(&p))
}

fn prefix_dir() -> Option<PathBuf> {
    std::env::var_os("PREFIX").map(|p| canonical(Path::new(&p)))
}

/// Whether this folder was trusted before.
pub fn is_trusted(config: &Config, cwd: &Path) -> bool {
    let cwd = canonical(cwd);
    config
        .trusted_folders
        .iter()
        .any(|p| canonical(Path::new(p)) == cwd)
}

/// Whether the startup gate should ask. Exact folder match: trusting one
/// folder does not silently trust its children.
pub fn needs_prompt(config: &Config, cwd: &Path) -> bool {
    needs_prompt_in(config, cwd, home_dir().as_deref(), prefix_dir().as_deref())
}

fn needs_prompt_in(
    config: &Config,
    cwd: &Path,
    home: Option<&Path>,
    prefix: Option<&Path>,
) -> bool {
    let cwd = canonical(cwd);
    if is_trusted(config, &cwd) {
        return false;
    }
    sensitive(&cwd, home, prefix) || !is_project(&cwd)
}

/// Remember a trust decision and persist it. The path is added even when the
/// write fails, so the current session still proceeds with the answer the user
/// gave.
pub fn grant(config: &mut Config, cwd: &Path) -> Result<()> {
    let cwd = canonical(cwd);
    let path = cwd.display().to_string();
    if !config.trusted_folders.iter().any(|p| p == &path) {
        config.trusted_folders.push(path);
    }
    config.save()
}

/// Home, its ancestors, hidden/config directories under it, the Termux prefix,
/// and the system roots. These are protected even when they look like projects.
fn sensitive(cwd: &Path, home: Option<&Path>, prefix: Option<&Path>) -> bool {
    if let Some(home) = home {
        if cwd == home || home.starts_with(cwd) {
            return true;
        }
        if let Ok(rel) = cwd.strip_prefix(home) {
            if let Some(first) = rel.components().next() {
                let name = first.as_os_str().to_string_lossy();
                if name.starts_with('.') {
                    return true;
                }
                if matches!(
                    name.as_ref(),
                    "bin"
                        | "sbin"
                        | "lib"
                        | "libexec"
                        | "etc"
                        | "share"
                        | "var"
                        | "tmp"
                        | "opt"
                        | "usr"
                        | "storage"
                        | "Android"
                ) {
                    return true;
                }
            }
        }
    }
    if let Some(prefix) = prefix {
        if prefix != Path::new("/") && cwd.starts_with(prefix) {
            return true;
        }
    }
    matches!(
        cwd.to_string_lossy().as_ref(),
        "/" | "/bin"
            | "/sbin"
            | "/usr"
            | "/usr/bin"
            | "/usr/sbin"
            | "/etc"
            | "/var"
            | "/boot"
            | "/lib"
            | "/lib64"
            | "/opt"
            | "/dev"
            | "/proc"
            | "/sys"
            | "/root"
            | "/tmp"
            // macOS canonicalizes /tmp, /var and /etc under /private.
            | "/private"
            | "/private/tmp"
            | "/private/var"
            | "/private/etc"
            | "/System"
            | "/Library"
            | "/Applications"
            | "/Volumes"
    )
}

fn is_project(cwd: &Path) -> bool {
    if PROJECT_MARKERS.iter().any(|m| cwd.join(m).exists()) {
        return true;
    }
    // A subdirectory of a checkout is still project work.
    cwd.ancestors()
        .skip(1)
        .any(|d| d.join(".git").exists() || d.join(".hg").exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> &'static Path {
        Path::new("/home/u")
    }

    #[test]
    fn home_system_and_config_dirs_are_sensitive() {
        let h = home();
        assert!(sensitive(h, Some(h), None));
        assert!(sensitive(Path::new("/home"), Some(h), None));
        assert!(sensitive(Path::new("/home/u/bin"), Some(h), None));
        assert!(sensitive(Path::new("/home/u/.ssh"), Some(h), None));
        assert!(!sensitive(Path::new("/home/u/projects/app"), Some(h), None));
        assert!(sensitive(Path::new("/etc"), None, None));
        assert!(sensitive(Path::new("/private/tmp"), None, None));
        assert!(sensitive(Path::new("/private/var"), None, None));
        assert!(sensitive(Path::new("/System"), None, None));
        assert!(sensitive(
            Path::new("/opt/termux/bin"),
            None,
            Some(Path::new("/opt/termux"))
        ));
    }

    #[test]
    fn project_markers_skip_the_prompt_but_a_trusted_folder_always_skips_it() {
        let dir = std::env::temp_dir().join(format!("lc-trust-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let mut cfg = Config::default();
        assert!(needs_prompt_in(&cfg, &dir, None, None));
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"t\"\n").unwrap();
        assert!(!needs_prompt_in(&cfg, &dir, None, None));
        assert!(!needs_prompt_in(&cfg, &dir.join("src"), None, None));
        std::fs::remove_dir_all(&dir).ok();

        // Trust bypasses the non-project check.
        let plain = std::env::temp_dir().join(format!("lc-trust-plain-{}", std::process::id()));
        std::fs::create_dir_all(&plain).unwrap();
        assert!(needs_prompt_in(&cfg, &plain, None, None));
        let stored = canonical(&plain);
        cfg.trusted_folders.push(stored.display().to_string());
        assert!(!needs_prompt_in(&cfg, &plain, None, None));
        std::fs::remove_dir_all(&plain).ok();
    }
}
