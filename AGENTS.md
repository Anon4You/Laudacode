# AGENTS.md — instructions for AI coding agents working on Laudacode

## Project overview

Laudacode is a terminal-based AI coding agent written in pure Rust.
It talks to any OpenAI-compatible API (OpenAI, OpenRouter,
Groq, DeepSeek, Ollama/LM Studio, …) and can read/write/edit files, run shell
commands and fetch web pages inside the working directory.

Primary target platform is **Termux/Android** — keep dependencies minimal,
avoid OpenSSL (use rustls), avoid glibc-only code.

User documentation lives in `docs/` (one file per topic); keep `README.md` as a
short landing page and update the matching doc for user-facing changes.

## Build & test

```sh
cargo build            # debug build
cargo build --release  # optimized binary at target/release/laudacode
cargo clippy -- -D warnings
```

Run `cargo test` for the automated suite. Network-dependent tests are ignored by default. Also verify changes with a manual live run:

```sh
export OPENAI_BASE_URL="https://openrouter.ai/api/v1"
export OPENAI_API_KEY="<key>"
export OPENAI_MODEL="openai/gpt-4o-mini"
laudacode exec "list the files in this directory"
```

## Architecture

| File             | Responsibility                                                        |
|------------------|-----------------------------------------------------------------------|
| `src/main.rs`    | entry point, CLI dispatch, profile merging, provider subcommand handling |
| `src/cli.rs`     | clap definitions (`--profile`, `-i/--image`, `--json`, `--quiet`)   |
| `src/config.rs`  | config load/save (TOML or JSON), env precedence, profiles, provider resolution |
| `src/secrets.rs` | AES-256-GCM encrypted provider-key vault (`secrets.enc`/`secrets.key`, 0600); legacy inline-key migration; protected-path checks |
| `src/model_cache.rs` | disk cache of provider `/models` responses with 24h TTL and stale fallback for `/model` |
| `src/catalog.rs` | models.dev supplemental model catalog cache; stale/missing refreshes in background |
| `src/child_env.rs` | env scrubbing for MCP/LSP/sandboxed children and credential-variable removal for agent shells |
| `src/permissions.rs` | allow/ask/deny rule engine (wildcards per tool) gating tool execution |
| `src/trust.rs`    | startup folder-trust gate; home/system/non-project prompts, saved in `trusted_folders` |
| `src/provider`   | *(managed through `config.rs` + `repl.rs` helpers)*                   |
| `src/api.rs`     | OpenAI-compatible chat client, SSE streaming, tool-call accumulation, vision multipart messages |
| `src/agent.rs`   | agent loop (LLM ↔ tools), approval modes, system prompt, /compact, background job reconciliation; `ToolDone` carries full capped output plus a short preview |
| `src/tools.rs`   | tool schemas + execution: list_dir, read_file, write_file, edit_file, apply_patch, run_command, fetch_url, grep, glob, find_symbol, outline_symbols, ast_query, semantic_search, browser_screenshot, browser_inspect, browser_action, git, gh_pr, memory, lsp, update_plan, process tools |
| `src/processes.rs` | `ProcessManager`: long-lived processes across tool calls (pipes, own process group via setpgid, bounded 8 KiB output, stdin + EOF, 1 s stdin timeout, max 16, monotonic ids, group-kill on stop/drop, optional PTY and signals) |
| `src/symbols.rs` | tree-sitter AST symbol extraction/outlines/queries with heuristic fallback |
| `src/browser.rs` | headless screenshots (Playwright/Chromium/Firefox fallback) and Python Playwright DOM inspect/actions |
| `src/semantic.rs` | embedding-backed semantic search with binary vector cache and lexical fallback |
| `src/sandbox.rs` | opt-in bubblewrap command wrapper; explicit refusal off Linux/missing bwrap |
| `src/memory.rs` | `.laudacode/memory.json` and project rules helpers |
| `src/budget.rs` | token/cost budget guard and 75% context compaction threshold |
| `src/lsp.rs`   | stdio LSP client (framing, document sync, diagnostics, definitions/references/symbols/hover), per-extension server registry |
| `src/mcp.rs`   | stdio MCP client: JSON-RPC framing, `initialize` handshake, paged `tools/list`, `tools/call`, qualified `mcp__<server>__<tool>` names, per-server timeouts, notification/stderr capture, name-collision rejection |
| `src/diff.rs`    | dependency-free unified-diff engine (colored edit previews everywhere) |
| `src/agents.rs`  | specialist sub-agent registry (`delegate`), concurrent runner, background `async_delegate`/`poll_subagent`/`cancel_subagent` jobs |
| `src/patch.rs`   | V4A patch parser/applier (`*** Begin Patch` format)                   |
| `src/session.rs` | conversation persistence (~/.local/share/laudacode/sessions), resume by unique id |
| `src/plugins.rs` | npm plugin store: global installs with `--ignore-scripts`, manifest/convention discovery, skill + command directories |
| `src/clipboard.rs` | `/copy` backends: OSC 52 (tmux/screen passthrough), then termux-clipboard-set/wl-copy/xclip/xsel/pbcopy |
| `src/repl.rs`    | interactive REPL, slash commands, streaming UI, provider flows        |
| `src/theme.rs`   | 17 built-in color themes; one palette drives TUI, markdown, syntax and banner gradient |
| `src/effects.rs` | ambient particle effects in the banner band (petals/rain/lightning/…), xorshift PRNG, auto-pauses while streaming |
| `src/markdown.rs`| assistant markdown → styled transcript lines (theme colours, nested lists with hanging indents, labelled code fences highlighted via `syntax.rs`) |
| `src/syntax.rs`  | dependency-free syntax highlighter feeding code blocks and diff views  |

Precedence rules (do not break): **CLI flags > profile > env vars
(`OPENAI_API_KEY`, `OPENAI_BASE_URL`, `OPENAI_MODEL`) > config file**.

## Conventions

- Edition 2021, no async trait crates; keep it dependency-light.
- Errors: `anyhow::Result` everywhere; user-facing errors get context.
- Never commit real API keys — the `.gitignore` excludes local config files.
  Provider keys are encrypted at rest in `secrets.enc`/`secrets.key` under the
  config directory and never serialized into `config.toml` (`Provider.api_key`
  is `skip_serializing`); `Config::save` syncs the vault and `Config::load`
  migrates legacy inline keys. Agent child processes must not inherit
  credential-shaped env vars (`child_env::scrub_secrets`).
- Shell commands execute via `sh -c`; classify danger in
  `tools::is_dangerous_command` before touching approval logic.
- The `git` tool is allowlisted in three tiers
  (`GIT_READ`/`GIT_WRITE`/`GIT_ALWAYS_ASK`); `reset`, rebases and other history
  rewrites still go through `run_command` so the shell detector sees them.
  Remote `fetch`/`pull`/`push` take only validated argv tokens (never flags);
  `pull`/`push` and `checkout`/`stash` are `Danger::High` and ask in BUILD/PLAN,
  while FULL AUTO auto-approves the git tool (destructive forms like force
  push or `reset --hard` run through `run_command` and still hit the shell
  detector). FULL AUTO also auto-approves reads anywhere; only dangerous shell
  commands and writes outside the workspace still ask.
  `gh_pr` runs `gh`/`glab` with argv and stays hidden for writes
  in Plan mode. Git writes are excluded from `/undo` and post-edit hooks: which
  files they touched is only knowable by diffing against HEAD.
- `[sandbox]` is opt-in and Linux/`bwrap`-only; when enabled it wraps
  `run_command`/`start_process`, mounts the workspace read-write and scrubs the
  child environment. It must refuse loudly when unavailable, never silently run
  unsandboxed; `proot` is not a security boundary.
- Browser DOM/actions need Python Playwright and run each action in a fresh
  page; semantic search falls back to lexical ranking when `/embeddings` fails;
  async sub-agent jobs decline interactive approvals and are disabled under
  `[limits]` ceilings until a shared budget guard exists.
- Write containment is symlink-aware (`tools::contained_in_workspace*`);
  keep it that way when touching path handling.
- Tool outputs are truncated (`MAX_TOOL_OUTPUT`) — respect those limits.
- MCP is stdio-only and must degrade, never abort: a server that fails to
  connect is reported via `/mcp` and skipped, and the toolset for every other
  tool is unaffected. Connect servers on the *agent's* runtime — the stderr
  drain is a spawned task and a throwaway runtime cancels it.
- Folder trust is a startup gate: home, system/config, and non-project folders
  prompt once, `trusted_folders` stores canonical paths, and one-shot runs
  refuse untrusted folders (there is no TTY to ask). Keep the check before MCP,
  LSP, file discovery, or any model request.
- MCP resources are optional: `resources/list` is only called when the server
  advertises the capability, its failure is not a connect failure, and
  discovery uses a short budget so a wedged server cannot delay startup.
  Reads follow the same consent rules as MCP tools.
- Plugins are npm packages installed globally in `<config>/plugins` with
  `--ignore-scripts`; they contribute files only (`skills/`, `commands/`, or
  the `.laudacode/` layout), manifest paths may not escape the package, and
  only direct dependencies are registered. A legacy `.opencode/` folder
  inside the package is renamed to `.laudacode/` in the store on read.
- LSP servers are configured per extension (`[lsp_servers.*].filetypes` maps
  extension → LSP `languageId`); never guess a `languageId` from the
  extension, it is server-specific. Two servers claiming one extension is a
  load-time error.
- LSP framing is `Content-Length` over stdio — *not* the newline framing
  `mcp.rs` uses. `Lsp::notify` is the only writer, so the header cannot drift
  from the body length.
- Diagnostics are **asynchronous**. A first `publishDiagnostics` of zero
  problems does not mean the file is clean: `rust-analyzer` republishes
  `0 → 1 → 0 → 2` as its index settles, ~26s cold. Wait at most
  `diagnostics_secs` for quiescence and report "still analysing" when the
  budget runs out. Never render an unsettled result as clean — there is a
  test that asserts exactly that.
- `position_encoding` and `diagnostic_provider` need explicit serde renames
  (`positionEncoding`, `diagnosticProvider`); without them a server that
  speaks UTF-8 or inter-file diagnostics is silently mis-handled.
- Tool-facing lines/columns are **1-based**; the wire is **0-based UTF-16**.
  Convert in `to_lsp`, count characters in `to_byte_offset`. Mixing the two
  counters mis-places every position after an emoji.
- MCP tools are third-party code with uninspectable effects: no
  danger-based auto-approval, consent in BUILD/PLAN, silent only in FULL
  AUTO, overridable via `[permission.mcp]`. `plan = true` on a server is an
  explicit opt-in to PLAN mode, never a default.
- `Config::save` rewrites the whole file from the struct, so every section
  needs a `Config` field or it is silently deleted. There is a round-trip
  test per section for exactly this reason.
- Never hardcode colors — pull from `theme::get()` so `/theme` recolors everything.
