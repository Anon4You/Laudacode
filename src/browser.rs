//! Headless page screenshots, DOM inspection and simple interactions.
//!
//! No bundled engine and no new dependency: screenshots try the Playwright CLI
//! and `python -m playwright` (playwright-python) when on PATH, then
//! Chromium-family binaries, then Firefox. `LAUDACODE_BROWSER` overrides the
//! search with an explicit executable. Each available backend is tried in turn
//! and the first real screenshot wins; a missing or failing backend falls
//! through to the next.
//!
//! DOM snapshots, click/type/scroll actions and console/network error capture
//! use an installed Python Playwright module (`python3 -c` script), because the
//! plain CLI screenshot modes cannot interact with a page or expose runtime
//! errors. Every action runs in a fresh browser page and returns the updated
//! snapshot plus errors; there is no persistent browser session.
//!
//! shortcut: interactive commands require Python Playwright, not just the
//! Playwright CLI/Node package; there is also no persistent session between
//! calls. Upgrade to a long-lived Playwright/CDP process if multi-step state or
//! Node-only installs need support.

use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(30);
const INTERACT_TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Playwright,
    /// Playwright for Python invoked as `python -m playwright`.
    PlaywrightPy,
    Chromium,
    Firefox,
}

#[derive(Debug)]
struct Backend {
    path: PathBuf,
    kind: Kind,
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Infer which argument dialect a binary speaks from its file name. Explicit
/// `LAUDACODE_BROWSER` paths can point at any supported engine.
fn kind_for_path(path: &Path) -> Kind {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if name.contains("playwright") {
        Kind::Playwright
    } else if name.contains("firefox") {
        Kind::Firefox
    } else {
        Kind::Chromium
    }
}

fn candidates() -> Vec<Backend> {
    let mut out = Vec::new();
    let mut push = |path: PathBuf, kind: Kind| {
        if !out.iter().any(|b: &Backend| b.path == path) {
            out.push(Backend { path, kind });
        }
    };
    if let Some(explicit) = std::env::var_os("LAUDACODE_BROWSER") {
        if !explicit.is_empty() {
            let path = PathBuf::from(explicit);
            let kind = kind_for_path(&path);
            push(path, kind);
        }
    }
    if let Some(p) = find_in_path("playwright") {
        push(p, Kind::Playwright);
    }
    // Playwright for Python works even when the `playwright` wrapper is
    // missing or broken (and may have its own browser installs).
    for name in ["python3", "python"] {
        if let Some(p) = find_in_path(name) {
            push(p, Kind::PlaywrightPy);
            break;
        }
    }
    for name in [
        "chromium",
        "chromium-browser",
        "google-chrome",
        "google-chrome-stable",
        "headless_shell",
        "chrome",
    ] {
        if let Some(p) = find_in_path(name) {
            push(p, Kind::Chromium);
        }
    }
    for name in ["firefox", "firefox-esr"] {
        if let Some(p) = find_in_path(name) {
            push(p, Kind::Firefox);
        }
    }
    out
}

fn validate_url(url: &str) -> Result<String> {
    let parsed = reqwest::Url::parse(url.trim()).context("invalid URL")?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        bail!("only http(s) URLs are supported");
    }
    Ok(parsed.to_string())
}

/// Headless Playwright script used by `inspect` and `action`. Receives one JSON
/// argument; prints a text snapshot followed by captured console/network
/// errors. Kept as a string so no helper files are written into the workspace.
const INSPECT_SCRIPT: &str = r#"
import json, sys
from playwright.sync_api import sync_playwright

req = json.loads(sys.argv[1])
url = req["url"]
width = max(200, min(4000, int(req.get("width", 1280))))
height = max(200, min(4000, int(req.get("height", 800))))
kind = req.get("action", "inspect")
selector = req.get("selector") or ""
text = req.get("text") or ""
x = int(req.get("x", 0))
y = int(req.get("y", 500))

console_errors = []
network_errors = []
action_errors = []

def add(bucket, msg):
    s = " ".join(str(msg).split())
    if len(s) > 400:
        s = s[:400] + "…"
    if len(bucket) < 20:
        bucket.append(s)
    elif len(bucket) == 20:
        bucket.append("… more errors omitted")

def launch(p):
    attempts = [
        lambda: p.chromium.launch(headless=True, args=["--no-sandbox", "--disable-dev-shm-usage"]),
        lambda: p.chromium.launch(headless=True, channel="chrome"),
        lambda: p.chromium.launch(headless=True, channel="msedge"),
        lambda: p.firefox.launch(headless=True),
        lambda: p.webkit.launch(headless=True),
    ]
    last = None
    for attempt in attempts:
        try:
            return attempt()
        except Exception as e:
            last = e
    raise last

SNAPSHOT_JS = """
() => {
  const out = [];
  const clean = (s) => String(s || "").replace(/\\s+/g, " ").trim();
  const clip = (s, n) => { s = clean(s); return s.length > n ? s.slice(0, n) + "…" : s; };
  const visible = (el) => {
    try {
      const r = el.getBoundingClientRect();
      const st = getComputedStyle(el);
      return r.width > 0 && r.height > 0 && st.visibility !== "hidden" && st.display !== "none";
    } catch (_) { return false; }
  };
  const label = (el) => {
    let t = el.getAttribute("aria-label") || el.getAttribute("title") || "";
    if (!t && el.labels && el.labels.length) {
      t = Array.from(el.labels).map((l) => l.innerText || l.textContent || "").join(" ");
    }
    if (!t) t = el.getAttribute("placeholder") || el.getAttribute("alt") || el.getAttribute("name") || "";
    if (!t) t = el.innerText || el.textContent || "";
    return clip(t, 80);
  };
  out.push("TITLE: " + clip(document.title, 200));
  out.push("URL: " + location.href);
  const headings = [];
  for (const h of document.querySelectorAll("h1,h2,h3,h4,h5,h6")) {
    if (!visible(h)) continue;
    headings.push(h.tagName.toLowerCase() + ": " + clip(h.innerText || h.textContent, 160));
    if (headings.length >= 40) break;
  }
  out.push("HEADINGS:" + (headings.length ? "\\n- " + headings.join("\\n- ") : " (none)"));
  const interactive = [];
  const els = document.querySelectorAll("a[href],button,input,select,textarea,[role=button],[onclick]");
  for (const el of els) {
    if (!visible(el)) continue;
    const tag = el.tagName.toLowerCase();
    let d = tag;
    if (tag === "a") {
      d += " \\"" + label(el) + "\\" -> " + clip(el.getAttribute("href"), 160);
    } else if (tag === "input") {
      d += " type=" + (el.getAttribute("type") || "text") + " label=\\"" + label(el) + "\\"";
      if (el.getAttribute("name")) d += " name=" + el.getAttribute("name");
    } else if (tag === "select" || tag === "textarea") {
      d += " label=\\"" + label(el) + "\\"";
      if (el.getAttribute("name")) d += " name=" + el.getAttribute("name");
    } else {
      d += " \\"" + label(el) + "\\"";
    }
    if (el.id) d += " #" + el.id;
    if (el.getAttribute("role")) d += " role=" + el.getAttribute("role");
    interactive.push(d);
    if (interactive.length >= 80) {
      interactive.push("… more interactive elements omitted");
      break;
    }
  }
  out.push("INTERACTIVE:" + (interactive.length ? "\\n- " + interactive.join("\\n- ") : " (none)"));
  const forms = [];
  for (const f of document.querySelectorAll("form")) {
    if (!visible(f)) continue;
    const fields = Array.from(f.querySelectorAll("input,select,textarea"))
      .map((el) => label(el) || el.getAttribute("name") || el.getAttribute("type") || "field")
      .filter(Boolean);
    forms.push((f.getAttribute("action") || "(same page)") + " fields=[" + fields.join(", ") + "]");
    if (forms.length >= 20) break;
  }
  out.push("FORMS:" + (forms.length ? "\\n- " + forms.join("\\n- ") : " (none)"));
  const body = document.body ? (document.body.innerText || document.body.textContent || "") : "";
  out.push("TEXT EXCERPT:\\n" + clip(body, 1400));
  return out.join("\\n");
}
"""

with sync_playwright() as p:
    browser = None
    try:
        browser = launch(p)
        ctx = browser.new_context(viewport={"width": width, "height": height})
        page = ctx.new_page()
        page.on("console", lambda m: add(console_errors, f"console.{m.type}: {m.text}") if m.type == "error" else None)
        page.on("pageerror", lambda e: add(console_errors, f"pageerror: {e}"))
        page.on("requestfailed", lambda r: add(network_errors, f"requestfailed: {r.method} {r.url} ({r.failure})"))
        page.on("response", lambda r: add(network_errors, f"HTTP {r.status}: {r.method} {r.url}") if r.status >= 400 else None)
        try:
            page.goto(url, wait_until="domcontentloaded", timeout=20000)
        except Exception as e:
            add(action_errors, f"navigation: {e}")
        if kind == "click":
            try:
                page.locator(selector).first.click(timeout=10000)
            except Exception as e:
                add(action_errors, f"click {selector!r}: {e}")
        elif kind == "type":
            try:
                page.locator(selector).first.fill(text, timeout=10000)
            except Exception as e:
                add(action_errors, f"type {selector!r}: {e}")
        elif kind == "scroll":
            try:
                page.evaluate("([x, y]) => window.scrollBy(x, y)", [x, y])
            except Exception as e:
                add(action_errors, f"scroll: {e}")
        page.wait_for_timeout(250)
        snap = page.evaluate(SNAPSHOT_JS)
        print(snap)
        if action_errors:
            print("\nACTION ERRORS:\n- " + "\n- ".join(action_errors))
        if console_errors:
            print("\nCONSOLE ERRORS:\n- " + "\n- ".join(console_errors))
        else:
            print("\nCONSOLE ERRORS: (none)")
        if network_errors:
            print("\nNETWORK ERRORS:\n- " + "\n- ".join(network_errors))
        else:
            print("\nNETWORK ERRORS: (none)")
    except Exception as e:
        print("browser error: " + str(e), file=sys.stderr)
        sys.exit(1)
    finally:
        if browser is not None:
            try:
                browser.close()
            except Exception:
                pass
"#;

fn python_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for name in ["python3", "python"] {
        if let Some(p) = find_in_path(name) {
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

async fn run_inspect_script(payload: String) -> Result<String> {
    let pythons = python_candidates();
    if pythons.is_empty() {
        bail!(
            "no python3/python found — browser_inspect/browser_action need Python Playwright \
             (`pip install playwright && playwright install chromium`)"
        );
    }
    let deadline = Instant::now() + INTERACT_TIMEOUT;
    let mut failures = Vec::new();
    for python in pythons {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            failures.push("timed out before all python candidates were tried".into());
            break;
        }
        let mut cmd = tokio::process::Command::new(&python);
        cmd.arg("-c")
            .arg(INSPECT_SCRIPT)
            .arg(&payload)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        crate::child_env::scrub_secrets(&mut cmd);
        let output = match tokio::time::timeout(remaining, cmd.output()).await {
            Ok(Ok(o)) => o,
            Ok(Err(e)) => {
                failures.push(format!("{}: {e}", python.display()));
                continue;
            }
            Err(_) => {
                failures.push(format!("{}: timed out", python.display()));
                continue;
            }
        };
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !text.is_empty() {
                return Ok(text);
            }
        }
        let tail = stderr_tail(&output.stderr, 300);
        failures.push(format!(
            "{} (exit {:?}){}",
            python.display(),
            output.status.code(),
            if tail.is_empty() {
                String::new()
            } else {
                format!(": {tail}")
            }
        ));
    }
    bail!(
        "browser inspection failed — install Python Playwright (`pip install playwright && \
         playwright install chromium`), tried: {}",
        failures.join("; ")
    )
}

/// Render a token-efficient text DOM snapshot plus console/network errors.
pub async fn inspect(url: &str, width: u32, height: u32) -> Result<String> {
    let url = validate_url(url)?;
    let payload = serde_json::json!({
        "url": url,
        "width": width.clamp(200, 4000),
        "height": height.clamp(200, 4000),
        "action": "inspect",
    })
    .to_string();
    run_inspect_script(payload).await
}

/// Run one page action in a fresh browser page, then return the updated DOM
/// snapshot and console/network errors. `kind` must be click, type or scroll;
/// validation of required selector/text is the caller's job.
#[allow(clippy::too_many_arguments)]
pub async fn action(
    url: &str,
    kind: &str,
    selector: Option<&str>,
    text: Option<&str>,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> Result<String> {
    let url = validate_url(url)?;
    let kind = kind.trim().to_ascii_lowercase();
    if !matches!(kind.as_str(), "click" | "type" | "scroll") {
        bail!("unsupported browser action '{kind}' — use click, type or scroll");
    }
    if matches!(kind.as_str(), "click" | "type")
        && selector.map(str::trim).unwrap_or("").is_empty()
    {
        bail!("browser action '{kind}' needs a selector");
    }
    if kind == "type" && text.is_none() {
        bail!("browser action 'type' needs text");
    }
    let payload = serde_json::json!({
        "url": url,
        "width": width.clamp(200, 4000),
        "height": height.clamp(200, 4000),
        "action": kind,
        "selector": selector.unwrap_or(""),
        "text": text.unwrap_or(""),
        "x": x.clamp(-100_000, 100_000),
        "y": y.clamp(-100_000, 100_000),
    })
    .to_string();
    run_inspect_script(payload).await
}

fn command_for(
    backend: &Backend,
    url: &str,
    width: u32,
    height: u32,
    shot: &Path,
    profile: &Path,
) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(&backend.path);
    match backend.kind {
        Kind::Playwright | Kind::PlaywrightPy => {
            if backend.kind == Kind::PlaywrightPy {
                cmd.arg("-m").arg("playwright");
            }
            cmd.arg("screenshot")
                .arg(format!("--viewport-size={width},{height}"))
                .arg(url)
                .arg(shot);
        }
        Kind::Chromium => {
            cmd.arg("--headless")
                .arg("--disable-gpu")
                .arg("--no-sandbox")
                .arg("--hide-scrollbars")
                .arg("--disable-dev-shm-usage")
                .arg(format!("--window-size={width},{height}"))
                .arg(format!("--user-data-dir={}", profile.display()))
                .arg(format!("--screenshot={}", shot.display()))
                .arg(url);
        }
        Kind::Firefox => {
            cmd.arg("--headless")
                .arg("--no-remote")
                .arg(format!("--window-size={width},{height}"))
                .arg("--profile")
                .arg(profile)
                .arg("--screenshot")
                .arg(shot)
                .arg(url);
        }
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    crate::child_env::scrub_secrets(&mut cmd);
    cmd
}

fn stderr_tail(bytes: &[u8], max: usize) -> String {
    let text = String::from_utf8_lossy(bytes);
    let trimmed = text.trim();
    if trimmed.chars().count() <= max {
        trimmed.to_string()
    } else {
        let skip = trimmed.chars().count() - max;
        trimmed.chars().skip(skip).collect()
    }
}

/// Render `url` to a temporary PNG at `width` x `height`. Local/private URLs
/// are allowed on purpose (local dev servers are the main use case).
pub async fn screenshot(url: &str, width: u32, height: u32) -> Result<String> {
    let url = validate_url(url)?;
    let width = width.clamp(200, 4000);
    let height = height.clamp(200, 4000);
    let backends = candidates();
    if backends.is_empty() {
        bail!(
            "no headless browser found — install playwright, chromium/chrome or firefox on PATH, or set LAUDACODE_BROWSER"
        );
    }
    screenshot_with(&backends, &url, width, height).await
}

async fn screenshot_with(
    backends: &[Backend],
    url: &str,
    width: u32,
    height: u32,
) -> Result<String> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let tmp = std::env::temp_dir();
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let shot = tmp.join(format!("laudacode-shot-{}-{n}.png", std::process::id()));
    let profile = tmp.join(format!("laudacode-shot-profile-{}-{n}", std::process::id()));
    let deadline = Instant::now() + TIMEOUT;
    let mut failures: Vec<String> = Vec::new();

    for backend in backends {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            failures.push("timed out before all backends were tried".into());
            break;
        }
        let _ = std::fs::remove_file(&shot);
        let _ = std::fs::remove_dir_all(&profile);
        if let Err(e) = std::fs::create_dir_all(&profile) {
            failures.push(format!(
                "{}: creating profile dir failed: {e}",
                backend.path.display()
            ));
            continue;
        }
        let mut cmd = command_for(backend, url, width, height, &shot, &profile);
        let output = tokio::time::timeout(remaining, cmd.output()).await;
        let _ = std::fs::remove_dir_all(&profile);
        let output = match output {
            Ok(Ok(o)) => o,
            Ok(Err(e)) => {
                failures.push(format!("{}: {e}", backend.path.display()));
                continue;
            }
            Err(_) => {
                failures.push(format!("{}: timed out", backend.path.display()));
                continue;
            }
        };
        match std::fs::metadata(&shot) {
            Ok(meta) if meta.len() > 0 => {
                return Ok(format!(
                    "saved screenshot to {} ({width}x{height}) — use view_image to inspect it",
                    shot.display()
                ));
            }
            _ => {
                let tail = stderr_tail(&output.stderr, 300);
                failures.push(format!(
                    "{} (exit {:?}){}",
                    backend.path.display(),
                    output.status.code(),
                    if tail.is_empty() {
                        String::new()
                    } else {
                        format!(": {tail}")
                    }
                ));
            }
        }
    }
    bail!(
        "browser produced no screenshot — tried: {}",
        failures.join("; ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn url_validation_rejects_non_http_schemes() {
        assert!(validate_url("http://localhost:3000").is_ok());
        assert!(validate_url("https://example.com/a?b=c").is_ok());
        assert!(validate_url("file:///etc/passwd").is_err());
        assert!(validate_url("javascript:alert(1)").is_err());
        assert!(validate_url("-not-a-url").is_err());
    }

    #[test]
    fn backend_kind_detected_from_executable_name() {
        assert_eq!(kind_for_path(Path::new("playwright")), Kind::Playwright);
        assert_eq!(kind_for_path(Path::new("firefox-esr")), Kind::Firefox);
        assert_eq!(
            kind_for_path(Path::new("chromium-browser")),
            Kind::Chromium
        );
    }

    #[test]
    fn playwright_python_uses_module_invocation() {
        let backend = Backend {
            path: PathBuf::from("python3"),
            kind: Kind::PlaywrightPy,
        };
        let shot = std::env::temp_dir().join("s.png");
        let profile = std::env::temp_dir().join("p");
        let cmd = command_for(
            &backend,
            "http://localhost:3000",
            800,
            600,
            &shot,
            &profile,
        );
        let args: Vec<String> = cmd
            .as_std()
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            vec![
                "-m".to_string(),
                "playwright".to_string(),
                "screenshot".to_string(),
                "--viewport-size=800,600".to_string(),
                "http://localhost:3000".to_string(),
                shot.to_string_lossy().into_owned(),
            ]
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn screenshot_invokes_browser_and_returns_path() {
        let dir = std::env::temp_dir().join(format!("lc-browser-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let Some(shell) = find_in_path("sh") else {
            return;
        };
        let script = dir.join("fake-browser.sh");
        let body = format!(
            r#"#!{}
for a in "$@"; do
  case "$a" in --screenshot=*) printf 'PNG' > "${{a#--screenshot=}}";; esac
done
exit 0
"#,
            shell.display()
        );
        std::fs::write(&script, body).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let prev = std::env::var_os("LAUDACODE_BROWSER");
        std::env::set_var("LAUDACODE_BROWSER", &script);
        let out = screenshot("http://localhost:3000", 640, 480).await;
        match prev {
            Some(v) => std::env::set_var("LAUDACODE_BROWSER", v),
            None => std::env::remove_var("LAUDACODE_BROWSER"),
        }
        let out = out.expect("fake browser should succeed");
        assert!(out.contains("laudacode-shot-"), "{out}");
        let path = out
            .split_whitespace()
            .find(|w| w.ends_with(".png"))
            .expect("path in output");
        let meta = std::fs::metadata(path);
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(meta.unwrap().len() > 0);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn failing_backend_falls_back_to_next() {
        let dir = std::env::temp_dir().join(format!("lc-browser-fb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let Some(shell) = find_in_path("sh") else {
            return;
        };
        // First candidate (fake playwright) fails; second (fake chromium) wins.
        let bad = dir.join("playwright");
        std::fs::write(&bad, format!("#!{}\nexit 1\n", shell.display())).unwrap();
        std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o755)).unwrap();
        let good = dir.join("fake-chromium.sh");
        let body = format!(
            r#"#!{}
for a in "$@"; do
  case "$a" in --screenshot=*) printf 'PNG' > "${{a#--screenshot=}}";; esac
done
exit 0
"#,
            shell.display()
        );
        std::fs::write(&good, body).unwrap();
        std::fs::set_permissions(&good, std::fs::Permissions::from_mode(0o755)).unwrap();
        let backends = vec![
            Backend {
                path: bad,
                kind: Kind::Playwright,
            },
            Backend {
                path: good,
                kind: Kind::Chromium,
            },
        ];
        let out = screenshot_with(&backends, "http://localhost:3000", 640, 480)
            .await
            .expect("fallback candidate should succeed");
        let path = out
            .split_whitespace()
            .find(|w| w.ends_with(".png"))
            .expect("path in output");
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
