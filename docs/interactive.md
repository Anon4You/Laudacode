# Interactive reference

## Slash commands

| Command | Description |
|---|---|
| `/help` | Command overview |
| `/find [query]` | Search the transcript; `Enter`/`↓` next, `Shift+Enter`/`↑` previous, `Esc` closes |
| `/models` | Pick a model from any configured provider; recent and free choices first |
| `/model` | Alias of `/models` |
| `/approvals` | Switch approval mode |
| `/agents` | List sub-agents and roles |
| `/reasoning` | Set thinking depth: low, normal, medium, high, max |
| `/provider` | Manage providers (`add`, `list`, `show`, `use`) |
| `/theme` | Switch color theme with live preview |
| `/banner` | Select a different banner logo |
| `/effect` | Select an ambient effect |
| `/status` | Provider, model, session, usage, budget, hook, log, and network state |
| `/copy` | Copy the last answer to the system clipboard |
| `/sidebar` | Show, hide, or auto-fit the session sidebar; `show` forces it even on narrow terminals |
| `/update` | Check releases and install a newer binary |
| `/doctor` | Environment diagnostics without network or token use |
| `/debug` | Version, date, OS, terminal, session, provider, and model in a copyable dialog |
| `/usage` | Tokens and estimated cost for this session |
| `/archive` | Hide a session from `/resume` |
| `/mcp` | MCP server status, failures, and disabled servers |
| `/lsp` | Language server status, failures, and disabled servers |
| `/session` | Rename, search, list, or delete sessions |
| `/checkpoint [label]` | Mark a conversation branch point |
| `/checkpoints` | List checkpoints |
| `/branch <n\|id>` | Fork from a checkpoint |
| `/skills` | Searchable skill picker |
| `/plugin` | Install, list, or remove npm plugins (global, adds skills and slash commands) |
| `/diff` | Git diff of the working tree in a scrollable viewer: unified by default, `s` splits old/new (`u` returns) |
| `/review` | AI review of the current git diff |
| `/undo [N]` | Revert file changes from the last N turns |
| `/init` | Generate `AGENTS.md` |
| `/compact` | Summarize history to free context |
| `/clear` | Start a fresh conversation |
| `/retry` | Re-run the previous task |
| `/resume` | Restore a previous session |
| `/image <path>` | Attach an image to the next message |
| `/export` | Save the transcript as Markdown |
| `/quit` | Exit |

## Diagnostics dialogs

`/doctor`, `/debug`, `/status`, `/usage`, `/mcp`, and `/lsp` open in a
scrollable dialog instead of printing into the transcript, so the conversation
stays readable. `↑`/`↓` or `PageUp`/`PageDown` scroll, `c` copies the body,
`esc` closes, and tapping the title or footer works on touch screens. Copying
uses OSC 52 when available, so it also works over SSH and on Termux without
Termux:API; desktop clipboard tools are used as a fallback.

## Input prefixes

| Prefix | Effect |
|---|---|
| `@file` | Attach a file; contents are inlined into the prompt |
| `#note` | Save a memory to `AGENTS.md` |
| `!<command>` | Run a local shell command without the agent |

## Keyboard and touch

- Type `/` for command autocomplete; use `↑`/`↓` and `Tab`/`Enter` to complete.
  Type `?` on an empty composer for a shortcuts dialog.
- `Ctrl+O` expands full tool output and thinking in place; press again to
  collapse. Thought blocks stream live while the model thinks and then collapse
  to `+ Thought · 1.1s`; tap (or click) the block to toggle its body.
- `Ctrl+F` (or `/find [query]`) searches the transcript case-insensitively.
  Type in the search bar that replaces the hint strip; matches highlight in
  place and jump into view. `Enter`/`↓` next, `Shift+Enter`/`↑` previous,
  `Esc` closes; the prev/next/close controls are tappable.
- Prompts submitted while the agent is busy wait above the composer instead of
  being sent immediately. Tap a queued row (or `✎ edit`) to edit it and `×
  remove` to drop it; remaining prompts dispatch in order when the turn
  finishes. `/clear` discards queued prompts too.
- Shell commands appear as live cells with streamed output while they run; tap
  a finished command or tool result to expand its full output in place.
- Edits render colored diffs in the transcript. `/diff` opens a scrollable
  viewer, unified by default: `s` shows old/new side by side, `u` returns to
  unified, and `↑`/`↓`/`PgUp`/`PgDn`/`Home`/`End` or the wheel/touch swipe
  scroll. `Esc` closes the viewer.
- `Esc` interrupts the agent. When idle, `Esc` first clears a selection, then
  releases scroll-back, then clears the draft (saved to history so `↑`
  restores it).
- `Ctrl+B` toggles the banner.
- Scroll with two fingers, the mouse wheel, `PageUp`/`PageDown`, or `Home`/
  `End` on an empty composer. A single stray touch event is ignored, so a
  brush against the screen never moves the transcript. Output arriving below a
  scrolled-back view keeps the view still; tap the `↓ new output` / `↓ bottom`
  pill to jump back to the tail.
- Drag with the mouse (or a pointer) to select transcript text: `Ctrl+C` copies
  the selection, `Esc` clears it. Dragging never scrolls, and plain pointer
  movement does nothing.
- Composer editing: `←`/`→` move the caret, `Ctrl+←`/`Ctrl+→` move by word,
  `Home`/`End` jump to the line ends, `Delete` deletes forward, and
  `Ctrl+A`/`E`/`W`/`U`/`K` move to start/end, delete a word, or delete to
  start/end. On a multi-line draft `↑`/`↓` move between lines before falling
  back to history. The caret stays visible when the draft is taller than the
  box.
- Pickers and approval prompts open as bottom sheets sized to their content;
  tap picker rows or approval options directly. When the selected picker row is
  truncated (or when toggled with `Tab` or a tap), a detail pane wraps its full
  label, detail, and badge below the list. Tap the mode pill in the composer
  border to cycle modes, and tap inside the composer to place the caret.

## Sessions and checkpoints

Sessions are persisted automatically. Use `laudacode -c` or `--resume <id>` to
continue one, or manage them from inside the TUI:

```text
/session            rename, search, list, or delete sessions
/checkpoint [label] mark a conversation branch point
/checkpoints        list checkpoints
/branch <n|id>      fork from a checkpoint
```

## Related documentation

- [Skills](skills.md) — reusable Markdown playbooks
- [Themes and effects](features.md#terminal-experience) — UI customization
- [CLI](cli.md) — starting, resuming, and automating sessions
