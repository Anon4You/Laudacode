# Security

Laudacode is approval-driven: tool calls are classified and checked before they
touch your files, your shell, or the network.

## Approval modes

| `--mode` | TUI label | File edits | Shell commands | Dangerous commands |
|---|---|---|---|---|
| `suggest` (alias `ask`) | PLAN | Ask | Ask | Ask |
| `auto-edit` (default) | BUILD | Automatic | Ask | Ask |
| `full-auto` (alias `yolo`) | FULL AUTO | Automatic | Automatic | Always ask |

Answer `a` (always) on a prompt to approve the remainder of the session. Switch
modes at any time with `/approvals` or `Tab`.

## Per-tool permissions

Rules are glob patterns with `allow`, `ask`, or `deny`, evaluated last match
first:

```toml
[permission.bash]
"*"     = "ask"
"git *" = "allow"
"rm *"  = "deny"

[permission.edit]
"src/**" = "allow"
```

Unmatched tools fall back to danger classification. An approval prompt is always
a denial until answered; Enter and EOF deny.

MCP tools are third-party code whose effects cannot be inspected, so they get no
danger-based auto-approval. They ask for consent in BUILD and PLAN and are
silent only in FULL AUTO. Rules can override this per tool:

```toml
[permission.mcp]
"mcp__files__delete" = "deny"
"mcp__*"             = "ask"
```

## Folder trust

The first interactive run in `$HOME`, a system/config directory, or a folder
without project markers asks for folder access. The dialog explains that
Laudacode can read, edit, and run files there, subject to your permission
settings, and that folder settings can run code automatically.

- `y`/`Y` (Yes) trusts the folder and saves the decision in `trusted_folders`.
- `n`/`N` (No) exits without granting access.
- A saved path is matched exactly, so trusting one folder does not silently
  trust its children.
- One-shot runs (`exec` or a direct prompt) refuse an untrusted folder instead
  of prompting, because there is no terminal to ask in.

To revoke access, remove the path from `trusted_folders` in the config file.

## Execution boundaries

- Write paths are checked against the canonical workspace, including symlinked
  ancestors.
- Writes use a temporary file and rename; final-component symlinks are refused.
- Secret-bearing filenames are blocked before tool execution.
- MCP and LSP children receive a minimal environment allowlist plus their
  configured overrides.
- Shell commands are classified before approval. Dangerous commands ask even in
  FULL AUTO.
- Logs and prompt history are created with owner-only permissions on Unix.

## Related documentation

- [Configuration](configuration.md) — approval mode and permission settings
- [MCP](mcp.md) — tool semantics and consent rules
- [CLI](cli.md) — exit codes and automation flags
