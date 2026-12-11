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

OpenCode-style packages work unchanged: `.opencode/skills/<name>/SKILL.md`
and `.opencode/command/<name>.md` are also discovered when the plain
`skills/` or `commands/` directories are absent. That is the layout
`@dietrichgebert/ponytail` uses.

Laudacode never reads OpenCode's own config or cache (`~/.config/opencode`,
`~/.cache/opencode`, `opencode.jsonc`). The `.opencode/` path above is read
only *inside the installed plugin package*, and any manifest path that
escapes the package (including through a symlink) is rejected.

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

- Plugin skills appear in `/skills` immediately after installation; restart
  Laudacode to add their descriptions to the system prompt.
- Plugin commands are loaded at startup and refreshed immediately when you
  install or remove a plugin from the TUI. The `/` popup lists custom and
  plugin commands first, and names match case-insensitively (`/Deploy` and
  `/deploy` are the same command). Project commands still override plugin and
  global commands with the same name.
- Only direct dependencies are registered; packages pulled in transitively
  cannot inject skills or commands.

Plugins live in `~/.config/laudacode/plugins` (honoring
`LAUDACODE_CONFIG_DIR`). Remove them with `laudacode plugin remove` rather than
editing `node_modules` by hand.
