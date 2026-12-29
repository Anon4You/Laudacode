# Development

## Build and test

```sh
cargo build
cargo test
cargo clippy -- -D warnings
cargo build --release
```

Network-dependent tests are ignored by default. The release binary is written to
`target/release/laudacode`.

For a manual live check:

```sh
export OPENAI_BASE_URL="https://openrouter.ai/api/v1"
export OPENAI_API_KEY="<key>"
export OPENAI_MODEL="openai/gpt-4o-mini"
laudacode exec "list the files in this directory"
```

## Architecture

| Module | Responsibility |
|---|---|
| `src/main.rs` | Entry point, CLI dispatch, profile merging |
| `src/config.rs` | Config load/save, provider resolution, environment precedence |
| `src/trust.rs` | Startup folder-trust gate and saved per-folder decisions |
| `src/agent.rs` | Agent loop, approval handling, system prompt, compaction |
| `src/api.rs` | OpenAI-compatible client, SSE streaming, tool calls, embeddings, vision |
| `src/tools.rs` | Tool schemas and execution, git/PR helpers |
| `src/agents.rs` | Specialist registry, synchronous delegation, async job runner |
| `src/symbols.rs` | Tree-sitter AST outlines/queries and symbol search |
| `src/browser.rs` | Headless screenshots, DOM snapshots, browser actions |
| `src/semantic.rs` | Embedding index/cache with lexical fallback |
| `src/sandbox.rs` | Opt-in bubblewrap wrapper for shell tools |
| `src/memory.rs` | Project memory and rules files |
| `src/budget.rs` | Token/cost budgets and context telemetry |
| `src/permissions.rs` | Allow/ask/deny rule engine |
| `src/mcp.rs`, `src/lsp.rs` | Stdio MCP and LSP clients |
| `src/session.rs` | Conversation persistence, resume, archives, checkpoints |
| `src/plugins.rs` | Global npm plugin store, skill/command discovery |
| `src/repl.rs`, `src/tui.rs` | Interactive interface and rendering |
| `src/patch.rs`, `src/diff.rs` | Patch application and unified diffs |

See [`AGENTS.md`](../AGENTS.md) for detailed implementation invariants.

## Contributing

Issues and pull requests are welcome. Before submitting a change:

1. Run `cargo test`.
2. Run `cargo clippy -- -D warnings`.
3. Keep new dependencies out unless they are clearly justified.
4. Do not include API keys, tokens, or personal configuration in commits.

When changing user-facing behavior, update the matching file under `docs/`.
