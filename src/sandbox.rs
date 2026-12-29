//! Opt-in bubblewrap sandbox for shell tools.
//!
//! Linux only: `bwrap` mounts system binary directories read-only and exposes
//! the workspace (plus explicit user allowlists) inside a private mount
//! namespace. Android/Termux has no usable unprivileged mount namespace and
//! `proot` is not a security boundary, so enabling the sandbox there fails
//! loudly instead of pretending containment.

use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};

use crate::config::Sandbox;

/// System executable/library trees mounted read-only so `sh` and normal
/// toolchains can run. `/etc` is deliberately not mounted: it can hold host
/// credentials/config and should be granted explicitly via `allow_read`.
const SYSTEM_RO: &[&str] = &[
    "/usr",
    "/bin",
    "/sbin",
    "/lib",
    "/lib64",
    "/lib32",
    "/nix/store",
];

#[derive(Debug, Clone)]
pub struct Prepared {
    pub program: String,
    pub args: Vec<String>,
    pub hardened: bool,
    workspace: Option<PathBuf>,
}

impl Prepared {
    /// Scrub inherited secrets and point HOME/temp inside the sandbox when
    /// hardened. Unhardened commands keep their historical environment.
    pub fn apply_env(&self, cmd: &mut tokio::process::Command) {
        if !self.hardened {
            return;
        }
        let Some(ws) = &self.workspace else {
            return;
        };
        crate::child_env::scrub(cmd);
        cmd.env("HOME", ws);
        cmd.env("TMPDIR", "/tmp");
        cmd.env("TMP", "/tmp");
        cmd.env("TEMP", "/tmp");
    }
}

fn expand_extra(cwd: &Path, raw: &str) -> Result<PathBuf> {
    let s = raw.trim();
    anyhow::ensure!(!s.is_empty(), "sandbox allowlist path must not be empty");
    anyhow::ensure!(!s.contains('\0'), "sandbox path contains a NUL byte");
    let raw_path = if s == "~" {
        PathBuf::from(std::env::var_os("HOME").context("HOME is not set; use an absolute path")?)
    } else if let Some(rest) = s.strip_prefix("~/") {
        PathBuf::from(std::env::var_os("HOME").context("HOME is not set; use an absolute path")?)
            .join(rest)
    } else {
        PathBuf::from(s)
    };
    let joined = if raw_path.is_absolute() {
        raw_path
    } else {
        cwd.join(raw_path)
    };
    joined
        .canonicalize()
        .with_context(|| format!("sandbox allowlist path '{}' does not exist", joined.display()))
}

fn build_bwrap_args(
    ws: &Path,
    command: &str,
    allow_read: &[PathBuf],
    allow_write: &[PathBuf],
) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let mut push = |s: &str| args.push(s.to_string());
    for flag in [
        "--die-with-parent",
        "--new-session",
        "--unshare-user",
        "--unshare-pid",
        "--unshare-uts",
        "--unshare-ipc",
        "--cap-drop",
    ] {
        push(flag);
        if flag == "--cap-drop" {
            push("ALL");
        }
    }
    for dir in SYSTEM_RO {
        if Path::new(dir).exists() {
            push("--ro-bind");
            push(dir);
            push(dir);
        }
    }
    // Private temp first, then the workspace: a workspace located under
    // /tmp (tests, temp projects) must remain visible over the tmpfs.
    push("--tmpfs");
    push("/tmp");
    push("--proc");
    push("/proc");
    push("--dev");
    push("/dev");
    for extra in allow_read {
        push("--ro-bind");
        push(&extra.to_string_lossy());
        push(&extra.to_string_lossy());
    }
    let ws_s = ws.to_string_lossy().into_owned();
    push("--bind");
    push(&ws_s);
    push(&ws_s);
    for extra in allow_write {
        push("--bind");
        push(&extra.to_string_lossy());
        push(&extra.to_string_lossy());
    }
    push("--chdir");
    push(&ws_s);
    push("--");
    push("sh");
    push("-c");
    push(command);
    args
}

/// Build the program/argv for `command` in `cwd`, optionally wrapped in bwrap.
pub fn prepare(config: &Sandbox, cwd: &Path, command: &str) -> Result<Prepared> {
    if !config.enabled {
        return Ok(Prepared {
            program: "sh".into(),
            args: vec!["-c".into(), command.into()],
            hardened: false,
            workspace: None,
        });
    }
    if cfg!(not(target_os = "linux")) {
        bail!(
            "[sandbox] enabled but bubblewrap containment is only available on Linux. \
             Android/Termux proot/chroot is not an enforceable security boundary; \
             install/use Linux bwrap or disable [sandbox]."
        );
    }
    if !crate::doctor::have("bwrap") {
        bail!(
            "[sandbox] enabled but `bwrap` (bubblewrap) was not found on PATH. \
             Install bubblewrap or disable [sandbox] in config."
        );
    }
    let ws = cwd
        .canonicalize()
        .with_context(|| format!("resolving sandbox workspace {}", cwd.display()))?;
    anyhow::ensure!(
        ws.parent().is_some(),
        "refusing to sandbox the filesystem root (workspace is {})",
        ws.display()
    );
    let mut allow_read = Vec::new();
    let mut allow_write = Vec::new();
    for p in &config.allow_read {
        allow_read.push(expand_extra(&ws, p)?);
    }
    for p in &config.allow_write {
        allow_write.push(expand_extra(&ws, p)?);
    }
    let args = build_bwrap_args(&ws, command, &allow_read, &allow_write);
    Ok(Prepared {
        program: "bwrap".into(),
        args,
        hardened: true,
        workspace: Some(ws),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_sandbox_is_plain_sh() {
        let cfg = Sandbox::default();
        let p = prepare(&cfg, Path::new("."), "echo hi").unwrap();
        assert!(!p.hardened);
        assert_eq!(p.program, "sh");
        assert_eq!(p.args, vec!["-c", "echo hi"]);
    }

    #[test]
    fn bwrap_args_confine_writes_and_hide_host_home() {
        let args = build_bwrap_args(
            Path::new("/work/project"),
            "touch x",
            &[PathBuf::from("/opt/toolchain")],
            &[PathBuf::from("/var/cache/build")],
        );
        let joined = args.join("\n");
        assert_eq!(args.last().map(String::as_str), Some("touch x"));
        assert!(joined.contains("--die-with-parent"));
        assert!(joined.contains("--unshare-pid"));
        assert!(joined.contains("--bind\n/work/project\n/work/project"));
        assert!(joined.contains("--ro-bind\n/opt/toolchain\n/opt/toolchain"));
        assert!(joined.contains("--bind\n/var/cache/build\n/var/cache/build"));
        assert!(!joined.contains("--bind\n/\n/"));
        assert!(!joined.contains("--ro-bind\n/etc\n/etc"));
        // tmpfs /tmp must precede the workspace bind so a workspace under /tmp
        // is mounted over it rather than hidden by it.
        let tmp = args.iter().position(|a| a == "--tmpfs").unwrap();
        let bind = args
            .windows(3)
            .position(|w| w == ["--bind", "/work/project", "/work/project"])
            .unwrap();
        assert!(tmp < bind, "workspace bind must come after tmpfs /tmp");
        assert!(args.windows(2).any(|w| w == ["--", "sh"]));
        assert!(args.windows(2).any(|w| w == ["-c", "touch x"]));
    }

    #[test]
    fn allowlist_paths_are_canonicalized_and_missing_paths_fail() {
        let dir = std::env::temp_dir().join(format!("lc-sbx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let expected = dir.canonicalize().unwrap();
        assert_eq!(expand_extra(Path::new("."), dir.to_str().unwrap()).unwrap(), expected);
        let err = expand_extra(&expected, "definitely-missing-lc-sbx").unwrap_err();
        assert!(format!("{err:#}").contains("does not exist"), "{err:#}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn enabled_sandbox_refuses_without_a_backend() {
        let cfg = Sandbox {
            enabled: true,
            ..Default::default()
        };
        let res = prepare(&cfg, Path::new("."), "echo hi");
        // On Linux with bwrap installed the prepare succeeds; otherwise the
        // error must be an explicit refusal, never a silent unsandboxed run.
        match res {
            Err(e) => {
                let msg = format!("{e:#}");
                assert!(
                    msg.contains("bwrap") || msg.contains("bubblewrap") || msg.contains("Linux"),
                    "unexpected refusal: {msg}"
                );
            }
            Ok(p) => assert!(p.hardened && p.program == "bwrap", "wrong backend"),
        }
    }
}
