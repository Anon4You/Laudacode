<div align="center">

# Laudacode

**A terminal-native AI coding agent built in Rust.**

Read, edit, search, run, and verify code through a fast, approval-driven TUI.<br/>
Runs on Termux, Linux, and macOS. Connects to any OpenAI-compatible API.

[![CI](https://github.com/Anon4You/Laudacode/actions/workflows/ci.yml/badge.svg)](https://github.com/Anon4You/Laudacode/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Anon4You/Laudacode?sort=semver)](https://github.com/Anon4You/Laudacode/releases)
[![Rust 1.75+](https://img.shields.io/badge/Rust-1.75%2B-orange)](https://www.rust-lang.org)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

<img src="./img/laudacode.jpg" alt="Laudacode terminal interface" width="100%"/>

</div>

---

## Overview

Laudacode brings an agentic coding workflow to the terminal without a Node.js
runtime, a bundled toolchain, or an OpenSSL dependency. It reads the workspace,
edits files, runs commands, searches code, queries language servers, and fetches
documentation while configurable approval rules gate every mutation.

| | |
|---|---|
| **Runtime** | Rust 1.75+, Tokio, reqwest with rustls |
| **Platforms** | Termux/Android, Linux, macOS |
| **Interface** | Interactive TUI, one-shot execution, JSON event output |
| **Providers** | Any OpenAI-compatible API; keyless presets included |
| **License** | MIT |

### Why Laudacode

- **Review before mutation.** Inline colored diffs, a scrollable `/diff` viewer
  with split compare, danger-classified commands, and symlink-aware write
  containment.
- **Any OpenAI-compatible provider.** OpenAI, OpenRouter, Groq, DeepSeek,
  Together, Ollama, LM Studio, vLLM, and custom gateways, with keyless presets
  for a zero-config start.
- **Termux-first.** One pure-Rust binary with keyboard and touch input, adaptive
  layouts, and 17 built-in themes.
- **More than file edits.** MCP tools, LSP diagnostics and navigation, local Git,
  managed processes, web access, skills, and sub-agents.
- **Durable session state.** Persistent conversations, resume, checkpoints and
  branching, multi-turn undo, and budget guardrails.
- **Boring dependencies.** Small, auditable, and rustls-only.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/Anon4You/Laudacode/main/install.sh | sh
laudacode --version
```

The installer prefers a checksum-verified prebuilt binary and falls back to a
source build. See [Installation](docs/installation.md) for Termux and macOS
instructions.

## Quick start

```sh
export OPENAI_API_KEY="sk-or-v1-..."
export OPENAI_BASE_URL="https://openrouter.ai/api/v1"
export OPENAI_MODEL="openai/gpt-4o-mini"

laudacode
```

Or configure a provider from inside the TUI with `/provider add`. The keyless
`aitopia` preset is the default, so a fresh installation can start immediately.

One-shot execution:

```sh
laudacode exec "explain what this repository does"
```

See [Quick start](docs/quickstart.md) for provider presets and more examples.

## Documentation

| Document | What it covers |
|---|---|
| [Installation](docs/installation.md) | Installer, Termux/Linux/macOS builds, updates |
| [Quick start](docs/quickstart.md) | Provider setup and the first task |
| [Features](docs/features.md) | Agent, safety, integration, and TUI capabilities |
| [Configuration](docs/configuration.md) | Config file, environment variables, profiles, hooks |
| [Providers](docs/providers.md) | Presets, keyless defaults, provider management |
| [Security](docs/security.md) | Approval modes, permissions, folder trust, boundaries |
| [CLI reference](docs/cli.md) | One-shot mode, flags, and exit codes |
| [Interactive reference](docs/interactive.md) | Slash commands, prefixes, keyboard/touch, sessions |
| [Skills](docs/skills.md) | Skill format and discovery |
| [Plugins](docs/plugins.md) | npm packages that add skills and slash commands |
| [MCP](docs/mcp.md) | Stdio tool servers and resources |
| [LSP](docs/lsp.md) | Language servers and the `lsp` tool |
| [Development](docs/development.md) | Build, test, architecture, contributing |

## Contributing

Issues and pull requests are welcome. Run `cargo test` and
`cargo clippy -- -D warnings` before opening a PR, and keep new dependencies out
unless they are clearly justified. See [Development](docs/development.md) for
architecture notes and [`AGENTS.md`](AGENTS.md) for implementation invariants.

## License

MIT. See [LICENSE](LICENSE).

<div align="center"><sub>Built by Anon4You</sub></div>
