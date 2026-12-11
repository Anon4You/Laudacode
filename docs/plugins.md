# Plugins

A plugin is an npm package that ships **skills** and **slash commands**.
Plugins install once, globally, and are available in every project — the same
shelf as `~/.config/laudacode/skills`.

## Install

```sh
laudacode plugin install @user/plugin
laudacode plugin install @user/plugin@1.2.0
laudacode plugin list
laudacode plugin remove @user/plugin
```

Inside the TUI, the same operations work as a slash command:

```text
/plugin install @user/plugin
/plugin list
/plugin remove @user/plugin
```

`-g` is still accepted but unnecessary: there is no per-project plugin store.

npm must be on `PATH` (`pkg install nodejs` on Termux). Installs always use
`--ignore-scripts`, so npm lifecycle scripts never execute; a plugin can only
contribute files.

## Package layout

```text
my-plugin/
├── package.json
├── skills/<name>/SKILL.md
└── commands/<name>.md
```

`package.json` can point elsewhere inside the package:

```json
{
  "name": "@user/my-plugin",
  "version": "1.0.0",
  "laudacode": { "skills": "packs/skills", "commands": "packs/commands" }
}
```

Without the `laudacode` field, `skills/` and `commands/` at the package root
are used. A manifest cannot point outside its own package (symlinks included).

- Plugin skills appear in `/skills` immediately after installation.
- Plugin commands (`/<name>.md`) are read at startup, so restart Laudacode to
  pick up newly installed commands. The skill descriptions injected into the
  system prompt also refresh on the next launch. Project commands still
  override plugin and global commands with the same name.
- Only direct dependencies are registered; packages pulled in transitively
  cannot inject skills or commands.

Plugins live in `~/.config/laudacode/plugins` (honoring
`LAUDACODE_CONFIG_DIR`). Remove them with `laudacode plugin remove` rather than
editing `node_modules` by hand.
