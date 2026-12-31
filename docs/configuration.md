# Configuration

Precedence is:

```text
CLI flags > profile (--profile) > environment variables > config file
```

## Environment variables

| Variable | Purpose |
|---|---|
| `OPENAI_API_KEY` | API key |
| `OPENAI_BASE_URL` | Provider endpoint, e.g. `https://api.groq.com/openai/v1` |
| `OPENAI_MODEL` | Model name |
| `OPENAI_REASONING_EFFORT` | Optional reasoning hint |
| `LAUDACODE_CONFIG` | Config file path |
| `LAUDACODE_CONFIG_DIR` | Config directory override |
| `LAUDACODE_PROVIDER` | Active provider name |
| `LAUDACODE_EMBED_MODEL` | Embedding model for `semantic_search` (default `text-embedding-3-small`) |

## Config file

The default location is `~/.config/laudacode/config.toml`; JSON is also
supported. A complete annotated example is available in
[`config.example.toml`](../config.example.toml).

```toml
active_provider = "openrouter"
approval_mode   = "suggest"

[providers.openrouter]
base_url = "https://openrouter.ai/api/v1"
model    = "openai/gpt-4o-mini"

[providers.openrouter.headers]
"HTTP-Referer" = "https://github.com/Anon4You/Laudacode"
"X-Title"      = "Laudacode"

[profiles.fast]
provider = "groq"
model    = "llama-3.3-70b-versatile"

[limits]
max_tokens   = 500000
max_cost_usd = 5.0

[pricing."anthropic/claude-sonnet-4"]
input  = 3.0
output = 15.0

[hooks]
post_edit = ["cargo fmt", "cargo clippy --quiet -- -D warnings"]
post_edit_timeout_secs = 30

[logging]
enabled = true
file    = "~/.local/share/laudacode/session.jsonl"

[network]
proxy     = "http://127.0.0.1:8080"
ca_bundle = "~/.config/laudacode/corp.pem"
# insecure = true

[sandbox]
enabled     = true
allow_read  = ["/opt/toolchain"]
allow_write = ["/var/cache/build"]
```

## API keys

API keys are never written to `config.toml`. Add a provider with
`/provider add` (or `laudacode provider add`), or pass a key through
`OPENAI_API_KEY` / `--api-key`. Stored keys live in `secrets.enc` under the
config directory, encrypted with AES-256-GCM using a random key in
`secrets.key` (both `0600`; same layout on Termux, Linux, macOS and Windows).
Old configs with inline `api_key = "..."` are migrated automatically on load
and the plaintext field is removed.

Agent tools refuse to read the config directory's config/vault files, and
shell/process children do not inherit credential-shaped environment variables
(such as `*_API_KEY`, `*_TOKEN`, `*_SECRET`, `*_PASSWORD`). To change a key
later use `/provider edit` or set the environment variable, which still takes
precedence over stored keys.

## Profiles

Profiles bundle provider and model overrides so you can switch setups without
editing the active configuration:

```sh
laudacode --profile fast
```

```toml
[profiles.fast]
provider = "groq"
model    = "llama-3.3-70b-versatile"
```

## Post-edit hooks

Only file-mutating tools trigger hooks. Each hook's exit status and first output
line are returned to the model. Touched paths are passed in
`$LAUDACODE_CHANGED_FILES` (newline-separated).

## Network

`[network]` accepts an HTTP/SOCKS5 `proxy`, a custom `ca_bundle`, and
`insecure = true` for self-signed endpoints. Retries use jittered backoff and
honor `Retry-After`.

## Sandbox

`[sandbox]` is off by default. Enabling it wraps `run_command` and
`start_process` in `bwrap` on Linux, mounting the workspace read-write, system
directories read-only, and extra paths from `allow_read`/`allow_write`.
It refuses to run when `bwrap` is missing or on non-Linux platforms
(Android/Termux included) rather than silently running unsandboxed. Network
access is not isolated. See [Security](security.md#shell-sandbox).

## Semantic search

`semantic_search` embeds workspace files through the active provider's
`/embeddings` endpoint and caches vectors under the config directory
(`semantic/`). Override the embedding model with `LAUDACODE_EMBED_MODEL`;
providers without embeddings fall back to lexical chunk ranking with a notice.

## Related documentation

- [Providers](providers.md) — presets and provider management
- [Security](security.md) — approval modes and per-tool permissions
- [MCP](mcp.md) and [LSP](lsp.md) — server configuration
