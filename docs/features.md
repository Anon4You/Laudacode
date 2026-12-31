# Features

## Agent capabilities

| Feature | Description |
|---|---|
| Agentic tool loop | Plans and executes multi-step tasks with model-selected tools. |
| File operations | `list_dir`, `read_file`, `write_file`, `edit_file`, `apply_patch`. |
| Search | `grep`, `glob`, regex mode, ignore rules, and context lines. `find_symbol`, `outline_symbols`, and `ast_query` use tree-sitter ASTs (Rust, Python, JS/TS, Go, C/C++, Java, HTML/CSS, JSON/TOML/YAML) with a line-heuristic fallback for other languages. `semantic_search` ranks workspace chunks via provider embeddings with a cached local index and lexical fallback. |
| Shell and processes | `run_command` plus managed dev servers, watchers, and REPLs. `start_process` supports an optional PTY (`pty: true`), and `send_signal` sends SIGINT/SIGTERM/SIGHUP/SIGKILL to a process group. Optional opt-in bubblewrap sandbox on Linux (`[sandbox]`). |
| Web access | `fetch_url` and DuckDuckGo-backed `web_search`. `browser_screenshot` renders http(s) pages (localhost included) through Playwright CLI, Python Playwright (`python -m playwright`), Chromium/Chrome, or Firefox from PATH, falling back through available backends; inspect the returned PNG via `view_image`. `browser_inspect` returns a text DOM snapshot plus console/network errors; `browser_action` clicks, types, or scrolls in a fresh Playwright page. |
| Git and PRs | Fixed allowlist for status, log, diff, show, blame, add, commit, branch, checkout, stash, and remote fetch/pull/push. `gh_pr` creates, lists, or views pull/merge requests via `gh` (or `glab`). History rewrites and `reset` still go through the visible shell gate. |
| Parallel reads | Independent read-only tool calls in one turn run concurrently; results remain in call order. |
| Sub-agents | `delegate` fans work out to `planner`, `researcher`, `coder`, `reviewer`, and `tester` with isolated contexts and reduced toolsets; results include per-agent status, token usage, and changed files. `async_delegate` starts up to four background jobs on their own threads; `poll_subagent` checks progress and reconciles usage/undo/hooks, `cancel_subagent` requests cooperative cancellation. |
| Skills | Markdown playbooks from user or workspace skill directories, loaded through a searchable picker. |
| Custom commands | Markdown commands in `.laudacode/commands/` with `$ARGUMENTS` and `$1`–`$9` expansion. |
| Project instructions | `AGENTS.md` is loaded automatically; `/init` generates one. `.laudacode/rules.md` and `.laudacode/memory.json` are loaded too, and the `memory` tool updates persistent project memory across sessions. |
| Context telemetry | Each request includes a transient note with current token usage vs the context window (`tokens_used`, `context_limit`, `usage_percentage`); sessions auto-compact at 75% usage. |
| Image input | Attach screenshots and photos for vision-capable models. |

## Safety and control

| Feature | Description |
|---|---|
| Approval modes | `suggest` (PLAN), `auto-edit` (BUILD), and `full-auto` with dangerous-command confirmation. |
| Per-tool permissions | Glob rules for shell, edits, reads, web fetches, and MCP tools. Last match wins. |
| Folder trust | Home, system, and non-project folders ask once before the session starts; the answer is saved. |
| Workspace containment | Symlink-aware path checks and atomic writes that refuse to escape the workspace. |
| Shell sandbox | Optional `[sandbox]` wraps `run_command`/`start_process` in `bwrap` on Linux: workspace read-write, system dirs read-only, allowlisted extra paths, scrubbed environment; refuses loudly when unavailable (Android/Termux is not supported). |
| Secret-file blocking | `.env*` and similar secret-bearing paths are denied to tools unless explicitly allowed. |
| Transactional patches | Multi-file patches stage every hunk before writing and roll back on failure. |
| Multi-turn undo | `/undo N` reverts file changes from the last N agent turns. |
| Budget guardrails | Token and cost ceilings, per-model pricing, and delegated-spend accounting. |
| Output isolation | MCP and LSP children receive an allowlisted environment, not API keys or cloud credentials. |
| Structured logs | Optional JSONL trail for tool calls, usage, hooks, and budget blocks; prompts and file contents are excluded. |
| Prompt defaults | No answer means deny. Enter and EOF both reject an approval prompt. |

## Integrations and operations

| Feature | Description |
|---|---|
| MCP servers | Any stdio MCP server; tools exposed as `mcp__<server>__<tool>`, resources listed and read on demand, with paged listings, timeouts, and collision rejection. |
| Language servers | Any stdio LSP server, with per-extension `languageId` mapping, diagnostics, definitions, references, symbols, and hover. |
| Post-edit hooks | Formatters, linters, and tests run after mutations; the result is fed back to the model. |
| Retries and proxies | Jittered backoff honoring `Retry-After`, plus HTTP/SOCKS5 proxies and custom CA bundles. |
| Session persistence | Continue, resume by id or name, archive, search, rename, and delete sessions. |
| Plugins | npm packages that add skills and slash commands; installed globally with `--ignore-scripts`, available in every project. |
| Checkpoints | Snapshot a conversation and branch from any checkpoint. |
| Observability | `/status`, `/usage`, `/doctor`, `/debug`, and `/mcp`/`/lsp` diagnostics in scrollable, copyable dialogs. |
| Automation | `exec` mode, `--json`, `--quiet`, profiles, and documented exit codes. |

## Terminal experience

| Feature | Description |
|---|---|
| Streaming UI | Token streaming, wrapped prompt blocks, GFM tables and task-list checkboxes, live tappable thought blocks with duration, streamed command output, tappable tool output plus `Ctrl+O` full view, `Ctrl+F` transcript search, editable/removable queued prompts, and elapsed time. |
| Syntax highlighting | Code blocks and diffs for Rust, Python, JavaScript/TypeScript, Go, C/C++, Java, shell, TOML, YAML, and JSON. |
| Themes | 17 built-in color themes, applied consistently across the UI. |
| Adaptive layout | Banner art collapses to a one-line header on small screens. |
| Sidebar control | `/sidebar show`, `hide`, or `auto`; `show` forces the dashboard even on narrow terminals. |
| Mouse and touch | Two-finger/wheel scroll, `PgUp`/`PgDn`/`Home`/`End`; stray touch events are ignored and a scrolled-back view stays put while output arrives. Drag selects text (`Ctrl+C` copies). Tap picker rows, the picker detail toggle, queued-prompt edit/remove controls, the mode pill, or the composer caret; `?` opens the shortcuts dialog. |
| Prompt history | Persistent `↑`/`↓` recall with draft restoration. |
| Ambient effects | Optional banner-only effects, automatically paused while streaming. |

## Related documentation

- [Configuration](configuration.md) — providers, profiles, limits, hooks
- [Security](security.md) — approvals, permissions, folder trust
- [MCP](mcp.md) and [LSP](lsp.md) — external tool and language servers
- [Interactive reference](interactive.md) — commands and keybindings
