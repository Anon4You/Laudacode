<img width="150" height="150" align="left" hspace="10" style="float: left; margin: 0 10px 0 0;" alt="Laudacode logo" src="img/logo.png">

# Laudacode

**A tiny, fast AI coding agent for Termux on Android.**

Built Android-first in Rust. One ~7 MB binary, no Node.js runtime, no OpenSSL —
and it runs on Linux and macOS too.

[![CI](https://img.shields.io/github/actions/workflow/status/Anon4You/Laudacode/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/Anon4You/Laudacode/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Anon4You/Laudacode?style=flat-square&label=release)](https://github.com/Anon4You/Laudacode/releases)
[![License](https://img.shields.io/github/license/Anon4You/Laudacode?style=flat-square&label=license)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.75%2B-dea584?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Size](https://img.shields.io/badge/binary-~7%20MB-8b5cf6?style=flat-square)](docs/installation.md)
[![Platforms](https://img.shields.io/badge/platform-Android%2FTermux%20%7C%20Linux%20%7C%20macOS-3ddc84?style=flat-square&logo=android&logoColor=white)](docs/installation.md)

<details>
<summary><b>See screenshot</b></summary>

<br />

<p align="center">
  <img src="img/screenshot.jpg" alt="Laudacode interactive terminal interface" width="720" />
  <br />
  <sub>Laudacode on Termux: streaming responses, tool calls, colored diffs, and diagnostics in one terminal.</sub>
</p>

</details>

## Overview

Laudacode is a terminal-native AI coding agent built for **Termux on Android**.
It plans multi-step work, reads and edits files, runs commands, searches code,
queries language servers, and shows every change as a reviewable diff — all from
a phone-sized TUI.

It is one ~7 MB Rust binary: no Node.js runtime, no Electron, no OpenSSL, no
bundled toolchain. It starts fast, stays lightweight, and runs the same on
Linux, macOS, and other Unix-like systems.

## Highlights

**Small and fast**

- Android-first: designed and tested for Termux, with touch scrolling, adaptive
  layouts, and no desktop-only dependencies.
- A single ~7 MB Rust binary — no Node.js runtime, no bundled toolchain, no
  OpenSSL.
- Fast native startup and low overhead, even on a phone.
- Also builds and runs on Linux, macOS, and other Unix-like systems.

**Agent**

- Multi-step tool loop with parallel read-only calls and streamed reasoning.
- File edits, `grep`/`glob` search, tree-sitter AST outlines and symbol queries,
  semantic code search, shell commands, managed processes, web fetch/search,
  browser DOM inspection/actions, and Git including remote fetch/pull/push and
  `gh_pr` pull-request workflows.
- Specialist sub-agents: `planner`, `researcher`, `coder`, `reviewer`, `tester`,
  plus background `async_delegate` jobs with polling and cancellation.
- Reusable skills, npm plugins, custom slash commands, `AGENTS.md`, persistent
  project memory, and image input.

**Safety**

- Three approval modes: PLAN, BUILD, and FULL AUTO.
- Per-tool `allow` / `ask` / `deny` glob rules; unmatched calls fall back to
  danger classification.
- One-time folder trust, symlink-aware workspace containment, secret-file
  blocking, and opt-in bubblewrap sandboxing for shell tools on Linux.
- Transactional multi-file patches, multi-turn `/undo`, and token/cost budgets
  with 75% context auto-compaction.

**Terminal**

- Streaming TUI with syntax-highlighted code and diffs.
- 17 built-in themes, an adaptive layout, touch scrolling, and a collapsible
  sidebar.
- Persistent sessions with checkpoints, branching, resume, and archives.
- MCP tools, LSP diagnostics and navigation, post-edit hooks, and structured
  logs.

## Install

### Termux / Android (recommended)

Laudacode is available from the [TermuxVoid repository](https://termuxvoid.github.io):

```sh
pkg install laudacode
```

Alternatively, install the latest prebuilt binary directly:

```sh
pkg install curl tar
curl -fsSL https://raw.githubusercontent.com/Anon4You/Laudacode/main/install.sh | sh
laudacode --version
```

The installer selects the right Android ABI (aarch64, armv7, x86_64, i686),
verifies checksums, and installs to `$PREFIX/bin` without `sudo`.

### Linux and macOS

The same one-liner works everywhere. Linux ships prebuilt x86_64 and aarch64
binaries (static musl and glibc); macOS builds from source. Pin a release with
`LAUDACODE_VERSION=vX.Y.Z`, or set `FORCE_BUILD=1` to skip prebuilt binaries.
See [Installation](docs/installation.md) for manual steps and updates.

### Build from source

```sh
git clone https://github.com/Anon4You/Laudacode.git
cd Laudacode
cargo build --release
./target/release/laudacode --version
```

Rust 1.75 or newer is required. The same source builds on Linux, macOS, and
other Unix-like systems.

## Quick start

Start a session from any project — on your phone or desktop:

```sh
cd your-project
laudacode
```

A keyless `aitopia` preset is the default, so the first session works without an
API key. To use your own provider, set the standard OpenAI environment
variables:

```sh
export OPENAI_API_KEY="sk-or-v1-..."
export OPENAI_BASE_URL="https://openrouter.ai/api/v1"
export OPENAI_MODEL="openai/gpt-4o-mini"
```

Or configure a provider inside the TUI with `/provider add`. Presets include
OpenRouter, OpenAI, Groq, DeepSeek, Together, Mistral, xAI, Ollama, LM Studio,
and custom OpenAI-compatible endpoints. A provider is saved only after a live
request proves the key and model work.

### One-shot and scripted use

```sh
laudacode "explain the architecture of this repository"
laudacode exec "fix the failing test in src/api.rs" --mode full-auto
laudacode exec "review the last commit" --json
```

Use `-c` to continue the last session, `--profile NAME` to switch provider and
model together, and `-i screenshot.png` to attach an image.

## Configuration

Configuration lives in `~/.config/laudacode/config.toml`; JSON is also
supported. CLI flags override profiles, profiles override environment variables,
and environment variables override the config file.

```toml
active_provider = "openrouter"
approval_mode   = "auto-edit"

[providers.openrouter]
base_url = "https://openrouter.ai/api/v1"
api_key  = "sk-or-v1-..."
model    = "openai/gpt-4o-mini"

[permission.bash]
"git *" = "allow"
"rm *"  = "deny"

[limits]
max_cost_usd = 5.0
```

See [`config.example.toml`](config.example.toml) for every section and
[Configuration](docs/configuration.md) for profiles, hooks, logging, and network
options.

## Security model

Laudacode defaults to reviewable actions, not blind execution:

- **PLAN** (`suggest`) — read-only; edits and commands ask first.
- **BUILD** (`auto-edit`, default) — file edits apply automatically; commands
  ask first.
- **FULL AUTO** (`full-auto`) — non-dangerous tools run automatically; dangerous
  commands always ask.

Prompts deny on Enter or EOF. Shell commands are danger-classified before
approval, writes are contained to the workspace, and secret-bearing files are
blocked unless explicitly allowed. One-shot runs refuse untrusted folders instead
of prompting. See [Security](docs/security.md) for the full model.

## Documentation

**Getting started**

- [Installation](docs/installation.md) — installer, prebuilt targets, updates
- [Quick start](docs/quickstart.md) — provider setup and first task
- [Providers](docs/providers.md) — presets, keyless defaults, provider management
- [Configuration](docs/configuration.md) — config file, profiles, hooks, network

**Using the agent**

- [Features](docs/features.md) — complete capability reference
- [Interactive reference](docs/interactive.md) — slash commands, prefixes, keys,
  and touch
- [Security](docs/security.md) — approval modes, permissions, folder trust
- [Skills](docs/skills.md) — reusable Markdown playbooks
- [Plugins](docs/plugins.md) — npm packages with skills and commands
- [MCP](docs/mcp.md) — stdio tool servers and resources
- [LSP](docs/lsp.md) — language servers, diagnostics, and navigation

**Reference and development**

- [CLI reference](docs/cli.md) — flags, one-shot mode, exit codes
- [Development](docs/development.md) — build, test, architecture
- [AGENTS.md](AGENTS.md) — implementation invariants for contributors

## Contributing

Issues, feature requests, and pull requests are welcome. Before opening a PR:

```sh
cargo test
cargo clippy -- -D warnings
```

Keep new dependencies out unless they are clearly justified, and update the
matching file under [`docs/`](docs/) for user-facing changes. See
[Development](docs/development.md) for architecture notes and
[`AGENTS.md`](AGENTS.md) for the project's implementation invariants.

## License

MIT — see [LICENSE](LICENSE).

<div align="center">
  <sub>Built for <a href="https://termux.dev">Termux</a>. Runs on Linux and macOS. Maintained by <a href="https://github.com/Anon4You">Anon4You</a>.</sub>
</div>
