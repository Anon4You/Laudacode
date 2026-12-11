# Language servers

Any stdio language server can provide compiler-grade diagnostics and navigation:

```toml
[lsp_servers.rust]
command = "rust-analyzer"
filetypes = { rs = "rust" }

[lsp_servers.c]
command = "clangd"
filetypes = { c = "c", h = "c" }
```

| Key | Default | Description |
|---|---|---|
| `command` | — | Executable to spawn (required) |
| `args` | `[]` | Arguments |
| `env` | `{}` | Additional environment variables |
| `filetypes` | `{}` | Extension (no dot) to LSP `languageId` |
| `enabled` | `true` | Keep configuration but skip startup |
| `root` | Agent cwd | Workspace root |
| `timeout_secs` | `90` | Per-request budget |
| `init_timeout_secs` | `120` | `initialize` handshake budget |
| `diagnostics_secs` | `5` | Time to wait for diagnostics to settle |

`filetypes` is explicit because LSP `languageId` values are server-specific. Two
servers claiming the same extension are rejected at load time.

## Diagnostics

Diagnostics are asynchronous. A first empty result does not mean the file is
clean; if the budget expires mid-analysis, Laudacode reports that analysis is
still in progress. After an edit, diagnostics are appended to the tool result
for files whose extension a configured server claims.

## The `lsp` tool

The agent can query the configured servers on demand:

```json
{ "action": "diagnostics", "path": "src/main.rs" }
{ "action": "definition", "path": "src/main.rs", "line": 12, "column": 5 }
{ "action": "references", "path": "src/lib.rs", "line": 30, "column": 9 }
{ "action": "symbols" }
{ "action": "hover", "path": "src/main.rs", "line": 5, "column": 1 }
```

Positions are 1-based. They are converted internally to the protocol's 0-based
UTF-16 units.

## Related documentation

- [MCP](mcp.md) — external tool servers
- [Features](features.md) — diagnostics alongside the rest of the toolset
- [Configuration](configuration.md) — the full config file
