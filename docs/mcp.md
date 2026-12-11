# MCP servers

Laudacode hosts tools from any stdio MCP server. Tools are exposed as
`mcp__<server>__<tool>`:

```toml
[mcp_servers.files]
command      = "mcp-server-filesystem"
args         = ["--root", "."]
timeout_secs = 60
```

| Key | Default | Description |
|---|---|---|
| `command` | — | Executable to spawn (required) |
| `args` | `[]` | Arguments |
| `env` | `{}` | Additional environment variables |
| `cwd` | Agent cwd | Child working directory |
| `enabled` | `true` | Keep configuration but skip startup |
| `timeout_secs` | `60` | Per-request budget; `0` uses the default |
| `plan` | `false` | Allow the server's tools in PLAN mode |

## Failure handling

A failed server is reported and skipped; it does not disable the rest of the
session. `/mcp` shows connection status and errors. Tool names are sanitized for
the model, while the original names are used on the wire. Two servers claiming
the same tool name are rejected.

## Resources

Servers that expose resources get two extra tools:

- `mcp_list_resources` lists the cached catalog.
- `mcp_read_resource` reads one URI as text.

Discovery is opt-in: only a server that advertises the capability is asked, so a
server without resources support is never poked. Failure there is not a connect
failure. Reads are third-party requests, so they follow the same consent rules
as MCP tools.

## Consent

MCP tools are third-party code whose effects cannot be inspected, so they get no
danger-based auto-approval. They ask for consent in BUILD and PLAN and are
silent only in FULL AUTO. Rules can override this per tool:

```toml
[permission.mcp]
"mcp__files__delete" = "deny"
"mcp__*"             = "ask"
```

## Related documentation

- [Security](security.md) — permission model and execution boundaries
- [Configuration](configuration.md) — the full config file
- [LSP](lsp.md) — language servers and diagnostics
