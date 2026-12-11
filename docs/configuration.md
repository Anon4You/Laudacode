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

## Config file

The default location is `~/.config/laudacode/config.toml`; JSON is also
supported. A complete annotated example is available in
[`config.example.toml`](../config.example.toml).

```toml
active_provider = "openrouter"
approval_mode   = "suggest"

[providers.openrouter]
base_url = "https://openrouter.ai/api/v1"
api_key  = "sk-or-v1-..."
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
```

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

## Related documentation

- [Providers](providers.md) — presets and provider management
- [Security](security.md) — approval modes and per-tool permissions
- [MCP](mcp.md) and [LSP](lsp.md) — server configuration
