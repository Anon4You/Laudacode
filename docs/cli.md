# CLI reference

```text
laudacode                          # interactive session
laudacode "quick question"         # one-shot prompt
laudacode exec "<task>"            # same as above
laudacode exec "<task>" --json     # JSON event lines
laudacode exec "<task>" --quiet    # suppress banner; results only
laudacode -P groq -m llama-3.3-70b-versatile
laudacode --profile fast
laudacode -i screenshot.png "what is wrong with this UI?"
laudacode --base-url http://localhost:11434/v1 \
  --api-key ollama --model qwen2.5-coder:7b
laudacode -c                       # continue last session
laudacode -y                       # shorthand for --mode full-auto
laudacode provider add|list|use|edit|remove <name>
laudacode plugin install|list|remove <name>
laudacode session checkpoints <id>
laudacode session branch <id> <checkpoint>
```

## One-shot mode

`exec` and a direct prompt run the same agent loop without the TUI. Output is
streamed to stdout; with `--json` each event is a machine-readable line and the
banner is suppressed. `--quiet` suppresses the banner but keeps normal text.

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | Any failure: bad arguments, provider errors, exhausted budget, or denied tools |

## Related documentation

- [Quick start](quickstart.md) — provider setup and first task
- [Interactive reference](interactive.md) — commands inside the TUI
- [Configuration](configuration.md) — flags, profiles, and precedence
