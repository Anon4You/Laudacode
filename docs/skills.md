# Skills

A skill is a directory containing `SKILL.md`. Frontmatter is optional: `name`
defaults to the directory name and `description` to the first body line.

```markdown
---
name: my-skill
description: >
  Shown in the picker and injected into the system prompt.
---
Full instructions. Only name and description reach the model; it reads this
file with `read_file` when the skill is relevant.
```

## Locations

Skills are loaded from:

- `~/.config/laudacode/skills/<name>/SKILL.md` — available in every project
- `.laudacode/skills/<name>/SKILL.md` — available in that workspace

Use `/skills` to open the searchable picker.

Plugins are npm packages that can ship several skills at once; install one
with `laudacode plugin install @user/plugin` or `/plugin install @user/plugin`.
See [Plugins](plugins.md).

## Related documentation

- [Interactive reference](interactive.md) — slash commands and input prefixes
- [Features](features.md) — skills alongside custom commands and sub-agents
