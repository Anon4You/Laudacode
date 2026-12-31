# Security

Laudacode is approval-driven: tool calls are classified and checked before they
touch your files, your shell, or the network.

## Approval modes

| `--mode` | TUI label | File edits | Shell commands | Dangerous commands |
|---|---|---|---|---|
| `suggest` (alias `ask`) | PLAN | Ask | Ask | Ask |
| `auto-edit` (default) | BUILD | Automatic | Ask | Ask |
| `full-auto` (alias `yolo`) | FULL AUTO | Automatic | Automatic | Outside-workspace writes and dangerous commands ask |

Answer `a` (always) on a prompt to approve the remainder of the session. Switch
modes at any time with `/approvals` or `Tab`. FULL AUTO auto-approves reads
(including outside the workspace), git actions and MCP calls; only dangerous
shell commands, writes outside the workspace, and explicit `ask` rules still
prompt.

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
- Secret-bearing filenames are blocked before tool execution, along with
  Laudacode's own config files and encrypted key vault.
- Provider API keys are encrypted at rest (AES-256-GCM in `secrets.enc`,
  owner-only permissions) instead of being stored in `config.toml`. Legacy
  inline keys are migrated automatically.
- Agent-run shells, background processes, git/gh commands and browser drivers
  have credential-shaped environment variables removed (`*_API_KEY`,
  `*_TOKEN`, `*_SECRET`, `*_PASSWORD`, …), so `env` cannot print provider keys.
  MCP and LSP children get a minimal environment allowlist plus their
  configured overrides.
- Shell commands are classified before approval. Dangerous commands ask even in
  FULL AUTO.
- Native git `checkout`/`stash`/`pull`/`push` ask in BUILD and PLAN; FULL AUTO
  auto-approves them. Destructive forms such as force push or `reset --hard`
  run through `run_command`, where the shell danger detector still asks.
  `gh_pr create` is a write action and is hidden in PLAN mode. Remote git
  operands are passed as argv and may not start with `-` (no `--force`/
  `--upload-pack` injection).
- `browser_action` can submit forms or trigger requests and asks outside FULL
  AUTO.
- Logs and prompt history are created with owner-only permissions on Unix.

## Shell sandbox

`[sandbox] enabled = true` runs `run_command` and `start_process` through
bubblewrap (`bwrap`) on Linux:

- The workspace is mounted read-write; system binary directories are read-only.
- `HOME` points at the workspace and `TMPDIR` at a private `/tmp`; the child
  environment is scrubbed of API keys and other secrets.
- Other host paths are hidden unless listed in `allow_read` (read-only) or
  `allow_write` (read-write).
- Network access is **not** isolated inside the sandbox; use permissions or a
  network policy if that matters.
- When `bwrap` is missing, or on non-Linux platforms (including
  Android/Termux), commands fail with an explicit refusal instead of running
  unsandboxed. `proot`/`chroot` is not treated as a security boundary.

## Related documentation

- [Configuration](configuration.md) — approval mode and permission settings
- [MCP](mcp.md) — tool semantics and consent rules
- [CLI](cli.md) — exit codes and automation flags
