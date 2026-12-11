# Providers

Laudacode talks to any OpenAI-compatible API, including OpenAI, OpenRouter,
Groq, DeepSeek, Together, Ollama, LM Studio, llama.cpp, vLLM, and custom
gateways. Requests are made over rustls; no OpenSSL is required.

## Built-in presets

`/provider add` offers presets for:

OpenRouter, OpenAI, Groq, DeepSeek, Together, Cerebras, Mistral, xAI, Fireworks,
SambaNova, DeepInfra, NVIDIA, Upstage, MiniMax, Hugging Face, GitHub Models,
Ollama, LM Studio, and custom endpoints.

A provider is saved only after a live request proves the key and model work.

## Keyless presets

`powerbrain` and `aitopia` need no API key. `aitopia` is the built-in default,
so a fresh installation can start immediately.

## Interactive setup

```sh
laudacode
/provider add      # choose a preset or enter a custom endpoint
/provider list     # configured providers
/provider show     # active provider details
/provider use NAME # switch provider
```

## CLI setup

The same flows are available without entering the TUI:

```sh
laudacode provider add
laudacode provider list
laudacode provider use tokenrouter
laudacode provider edit NAME
laudacode provider remove NAME
```

## Environment variables

`OPENAI_API_KEY`, `OPENAI_BASE_URL`, and `OPENAI_MODEL` configure a provider
without touching the config file. Precedence is documented in
[Configuration](configuration.md#environment-variables).

## Custom headers

Provider-specific headers can be set in the config file:

```toml
[providers.openrouter.headers]
"HTTP-Referer" = "https://github.com/Anon4You/Laudacode"
"X-Title"      = "Laudacode"
```

## Profiles

Profiles switch provider and model together:

```sh
laudacode --profile fast
```

See [Configuration](configuration.md#profiles) for the profile syntax.
