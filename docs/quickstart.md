# Quick start

## 1. Connect a provider

The standard OpenAI environment variables work with any compatible endpoint:

```sh
export OPENAI_API_KEY="sk-or-v1-..."
export OPENAI_BASE_URL="https://openrouter.ai/api/v1"
export OPENAI_MODEL="openai/gpt-4o-mini"
```

Or configure a provider interactively:

```sh
laudacode                 # opens the TUI
/provider                 # add, use, edit, list, or show providers
```

`/provider add` offers presets for OpenRouter, OpenAI, Groq, DeepSeek, Together,
Cerebras, Mistral, xAI, Fireworks, SambaNova, DeepInfra, NVIDIA, Upstage,
MiniMax, Hugging Face, GitHub Models, Ollama, LM Studio, and custom endpoints. A
configuration is saved only after a live request proves the key and model work.

Keyless presets `powerbrain` and `aitopia` need no API key. `aitopia` is the
built-in default, so a fresh installation can start immediately. See
[Providers](providers.md) for the full list and CLI flow.

## 2. Start a session

```sh
cd your-project
laudacode
```

The first interactive run in `$HOME`, a system/config directory, or a folder
without project markers asks you to trust the folder. The decision is saved and
later runs there skip the prompt. See [Security](security.md#folder-trust).

## 3. Run a single task

```sh
laudacode exec "explain what this repository does"
laudacode exec "add input validation to src/main.rs" --mode full-auto
```

## Next steps

- [Configuration](configuration.md) — config file, profiles, hooks, network
- [Interactive reference](interactive.md) — slash commands and keybindings
- [Features](features.md) — everything the agent can do
