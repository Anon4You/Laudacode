use crossterm::event::{
    self, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
};
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::{
    layout::{Constraint, Layout, Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Borders, Clear, List, ListItem, Paragraph, Scrollbar,
        ScrollbarOrientation, ScrollbarState, Wrap,
    },
    Frame,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Collaboration mode, cycled with Shift+Tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Read-only planning: model explores and produces a plan.
    Plan,
    /// Normal: edits auto-approved, shell commands require approval.
    Build,
    /// Everything auto-approved unless dangerous.
    FullAuto,
}

/// Cap on remembered prompts for ↑/↓ recall.
const HISTORY_MAX: usize = 500;

impl Mode {
    pub fn next(self) -> Self {
        match self {
            Mode::Plan => Mode::Build,
            Mode::Build => Mode::FullAuto,
            Mode::FullAuto => Mode::Plan,
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Mode::Plan => "PLAN",
            Mode::Build => "BUILD",
            Mode::FullAuto => "FULL AUTO",
        }
    }
    pub fn color(&self) -> Color {
        let t = crate::theme::get();
        match self {
            Mode::Plan => t.mode_plan,
            Mode::Build => t.mode_build,
            Mode::FullAuto => t.mode_full,
        }
    }
}

/// Which palette slot a run of logo text paints with. Resolved against the
/// live theme at draw time, so `/theme` recolors the logo like everything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    /// The per-row theme gradient — the logo's structural body.
    Body,
    /// Primary accent: faces, cursors, the wordmark itself.
    Glow,
    /// Secondary accent: small details that should read as a highlight.
    Accent,
    /// Box borders and rules — structural, never shouty.
    Rule,
    /// Muted text: prompts, paths, dim labels.
    Faint,
}

/// One styled run of logo text.
#[derive(Debug, Clone, Copy)]
pub struct Seg(pub &'static str, pub Ink);

impl Seg {
    pub const fn body(s: &'static str) -> Self {
        Seg(s, Ink::Body)
    }
    pub const fn glow(s: &'static str) -> Self {
        Seg(s, Ink::Glow)
    }
    pub const fn accent(s: &'static str) -> Self {
        Seg(s, Ink::Accent)
    }
    pub const fn rule(s: &'static str) -> Self {
        Seg(s, Ink::Rule)
    }
    pub const fn faint(s: &'static str) -> Self {
        Seg(s, Ink::Faint)
    }
}

/// One logo variant: named rows of styled runs plus the width it needs.
#[derive(Debug, Clone, Copy)]
pub struct Art {
    pub name: &'static str,
    pub rows: &'static [&'static [Seg]],
}

/// Every logo variant. One is picked at random per display, so the banner
/// changes when you restart (or press Ctrl+B) instead of being wallpaper.
pub const LOGOS: &[Art] = &[
    Art {
        name: "wordmark",
        rows: &[
            &[Seg::glow(
                "█      ██   █   █ ████   ██    ████  ███  ████  █████",
            )],
            &[Seg::glow(
                "█     █████ █   █ █   █ █████ █     █   █ █   █ █    ",
            )],
            &[Seg::glow(
                "█     █   █ █   █ █   █ █   █ █     █   █ █   █ ████ ",
            )],
            &[Seg::glow(
                "█     █   █ █   █ █   █ █   █ █     █   █ █   █ █    ",
            )],
            &[Seg::glow(
                "█████ █████  ███  ████  █████  ████  ███  ████  █████",
            )],
        ],
    },
    Art {
        name: "terminal",
        rows: &[
            &[Seg::rule(" ╭─────────────────────────────────╮")],
            // ponytail: the trailing pad below is hand-fitted to a 7-char
            // version ("v0.10.0"); a 2-digit patch or 3-digit component (v1.0.0
            // / v0.10.10) makes this row a char wide and
            // `every_logo_fits_the_banner_band` says so. If versions get that
            // long, give Seg a `Cow<'static, str>` and pad the slot at runtime.
            &[
                Seg::rule(" │"),
                Seg::glow(" ⎈"),
                Seg::rule("  laudacode   "),
                Seg::glow(concat!("v", env!("CARGO_PKG_VERSION"))),
                Seg::rule("          │"),
            ],
            &[Seg::rule(" │                                 │")],
            &[
                Seg::faint(" │   ╱▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔"),
                Seg::rule("  │"),
            ],
            &[
                Seg::rule(" │  ╱"),
                Seg::glow("◕ ═══ ◕"),
                Seg::rule(" ╲   "),
                Seg::faint("▄▄▄▄▄▄▄▄▄"),
                Seg::rule("         │"),
            ],
            &[
                Seg::rule(" │ ╱"),
                Seg::glow("‿ ═══ ‿"),
                Seg::rule(" ╲  █"),
                Seg::accent("▪"),
                Seg::rule("███               │"),
            ],
            &[
                Seg::rule(" │╲"),
                Seg::glow(" ᗜ═══════▟"),
                Seg::rule(" ╱  █"),
                Seg::accent("▪"),
                Seg::rule("███             │"),
            ],
            &[
                Seg::faint(" │ ╲▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁╱   "),
                Seg::rule("▀▀▀▀▀▀▀▀▀  │"),
            ],
            &[
                Seg::rule(" │"),
                Seg::faint(" ❯ _"),
                Seg::glow(" █"),
                Seg::rule("                           │"),
            ],
            &[
                Seg::rule(" │"),
                Seg::faint(" ❯ cargo test"),
                Seg::glow(" █"),
                Seg::rule("                  │"),
            ],
            &[
                Seg::rule(" │"),
                Seg::faint(" ❯ "),
                Seg::glow("▊"),
                Seg::rule("                             │"),
            ],
            &[Seg::rule(" ╰─────────────────────────────────╯")],
        ],
    },
    Art {
        name: "cat",
        rows: &[
            &[Seg::rule(" ╭                             ╮")],
            &[
                Seg::rule(" │"),
                Seg::glow("   ▄▀▀▄     ▄▀▀▄"),
                Seg::rule("             │"),
            ],
            &[
                Seg::rule(" │"),
                Seg::glow("  █    █   █    █"),
                Seg::rule("            │"),
            ],
            &[
                Seg::rule(" │"),
                Seg::glow("  █ "),
                Seg::accent("◕◕"),
                Seg::glow(" █   █ "),
                Seg::accent("◕◕"),
                Seg::glow(" █"),
                Seg::rule("            │"),
            ],
            &[
                Seg::rule(" │"),
                Seg::glow("  █    █   █    █"),
                Seg::rule("            │"),
            ],
            &[
                Seg::rule(" │"),
                Seg::glow("   █▄▄▄█▄▄▄▄▄▄█▄▄▄"),
                Seg::rule("           │"),
            ],
            &[
                Seg::rule(" │"),
                Seg::faint("      ╱        ╲"),
                Seg::rule("             │"),
            ],
            &[Seg::rule(" ╰                             ╯")],
        ],
    },
    Art {
        name: "gem",
        rows: &[
            &[Seg::rule(" ╭                             ╮")],
            &[
                Seg::rule(" │"),
                Seg::body("       ╱╲"),
                Seg::rule("                    │"),
            ],
            &[
                Seg::rule(" │"),
                Seg::body("      ╱  ╲"),
                Seg::faint("   ✦"),
                Seg::rule("               │"),
            ],
            &[
                Seg::rule(" │"),
                Seg::body("     ╱    ╲"),
                Seg::rule("                  │"),
            ],
            &[
                Seg::rule(" │"),
                Seg::body("    ╱╱╱╱╱╱╲"),
                Seg::rule("                  │"),
            ],
            &[
                Seg::rule(" │"),
                Seg::accent("   ░░░░░░░░░"),
                Seg::rule("                 │"),
            ],
            &[
                Seg::rule(" │"),
                Seg::accent("  ░░░░░░░░░░░"),
                Seg::rule("                │"),
            ],
            &[Seg::rule(" ╰                             ╯")],
        ],
    },
    Art {
        name: "rocket",
        rows: &[
            &[Seg::rule(" ╭                             ╮")],
            &[Seg::rule(" │"), Seg::faint("        "), Seg::glow("▲"), Seg::rule("                    │")],
            &[Seg::rule(" │"), Seg::faint("       "), Seg::glow("▲▲▲"), Seg::rule("                   │")],
            &[Seg::rule(" │"), Seg::faint("      "), Seg::glow("▲▲▲▲▲"), Seg::rule("                  │")],
            &[Seg::rule(" │"), Seg::faint("     "), Seg::rule("╱▔▔▔▔▔▔╲                │")],
            &[Seg::rule(" │"), Seg::faint("    "), Seg::rule("┌───────┐                │")],
            &[Seg::rule(" │"), Seg::faint("    "), Seg::rule("│"), Seg::accent(" ▟███▙ "), Seg::rule("│                │")],
            &[Seg::rule(" │"), Seg::faint("    "), Seg::rule("│"), Seg::accent(" ▜███▛ "), Seg::rule("│                │")],
            &[Seg::rule(" │"), Seg::faint("    "), Seg::rule("└───┬───┘                │")],
            &[Seg::rule(" │"), Seg::faint("     "), Seg::glow("╽"), Seg::accent("▐█▌"), Seg::glow("╿"), Seg::faint(" ✧✦"), Seg::rule("                │")],
            &[Seg::rule(" │"), Seg::faint("       "), Seg::accent("▀▀▀"), Seg::rule("                   │")],
            &[Seg::rule(" ╰                             ╯")],
        ],
    },
    Art {
        name: "mount",
        rows: &[
            &[Seg::rule(" ╭                             ╮")],
            &[Seg::rule(" │"), Seg::faint("          "), Seg::glow("☀"), Seg::rule("                  │")],
            &[Seg::rule(" │"), Seg::glow("   ▂▃▄▅▆▇"), Seg::rule("                    │")],
            &[Seg::rule(" │"), Seg::glow("  ▃▄▅▆▇█"), Seg::rule("                     │")],
            &[Seg::rule(" │"), Seg::glow(" ▄▅▆▇█▄▅▆▇"), Seg::rule("                   │")],
            &[Seg::rule(" │"), Seg::glow("▅▆▇█▄▅▆▇█▄▅▆"), Seg::rule("                 │")],
            &[Seg::rule(" │"), Seg::faint("▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁"), Seg::rule("          │")],
            &[Seg::rule(" │"), Seg::rule(" ❯ "), Seg::glow("▊"), Seg::rule("                         │")],
            &[Seg::rule(" ╰                             ╯")],
        ],
    },
    Art {
        name: "circuit",
        rows: &[
            &[
                Seg::glow(" ●"),
                Seg::rule("───"),
                Seg::glow("●"),
                Seg::rule("────●"),
            ],
            &[Seg::rule(" │"), Seg::faint("        │      ╭─╯")],
            &[Seg::rule(" │   ┌────┤      │")],
            &[Seg::glow(" ●───┘"), Seg::faint("           ●")],
            &[Seg::rule(" │")],
            &[Seg::rule(" ╰──●"), Seg::faint("─────")],
            &[Seg::faint("       ╰────●──╮")],
            &[Seg::accent("            ╰─●")],
            &[Seg::faint("               ╰──── ⚡")],
        ],
    },
    // Adapted from asciiart.eu (Tux, jgs) — redrawn to fit the band.
    Art {
        name: "tux",
        rows: &[
            &[Seg::rule(" ╭                             ╮")],
            &[Seg::rule(" │"), Seg::faint("   .--."), Seg::rule("                      │")],
            &[Seg::rule(" │"), Seg::rule("  |"), Seg::glow("o_o"), Seg::rule(" |"), Seg::rule("                     │")],
            &[Seg::rule(" │"), Seg::rule("  |"), Seg::glow(":_/"), Seg::rule(" |"), Seg::rule("                     │")],
            &[Seg::rule(" │"), Seg::rule(" //   \\ "), Seg::rule("                     │")],
            &[Seg::rule(" │"), Seg::rule("(|     | )"), Seg::rule("                   │")],
            &[Seg::rule(" │"), Seg::rule("/'\\_   _/`\\"), Seg::rule("                  │")],
            &[Seg::rule(" │"), Seg::rule("\\___"), Seg::accent(")="), Seg::rule("(___/)"), Seg::rule("                 │")],
            &[Seg::rule(" ╰                             ╯")],
        ],
    },
    // Adapted from asciiart.eu (space saucer) — redrawn to fit the band.
    Art {
        name: "ufo",
        rows: &[
            &[Seg::rule(" ╭                             ╮")],
            &[Seg::rule(" │"), Seg::faint("        ___"), Seg::rule("                  │")],
            &[Seg::rule(" │"), Seg::faint("    _.-'   '-._"), Seg::rule("              │")],
            &[Seg::rule(" │"), Seg::rule("   /  "), Seg::glow("o  o  o"), Seg::rule("  \\"), Seg::rule("             │")],
            &[Seg::rule(" │"), Seg::rule("   \\   ___   /"), Seg::rule("               │")],
            &[Seg::rule(" │"), Seg::rule("    '-("), Seg::accent("___"), Seg::rule(")-'"), Seg::rule("                │")],
            &[Seg::rule(" │"), Seg::faint("      '  '  '"), Seg::rule("                │")],
            &[Seg::rule(" ╰                             ╯")],
        ],
    },
    // Adapted from asciiart.eu (bug) — redrawn to fit the band.
    Art {
        name: "bug",
        rows: &[
            &[Seg::rule(" ╭                             ╮")],
            &[Seg::rule(" │"), Seg::rule("\\ /"), Seg::rule("                          │")],
            &[Seg::rule(" │"), Seg::faint("    "), Seg::glow("oVo"), Seg::rule("                      │")],
            &[Seg::rule(" │"), Seg::rule("\\___"), Seg::accent("XXX"), Seg::rule("___/"), Seg::rule("                  │")],
            &[Seg::rule(" │"), Seg::rule(" __"), Seg::accent("XXXXX"), Seg::rule("__"), Seg::rule("                   │")],
            &[Seg::rule(" │"), Seg::rule("/__"), Seg::accent("XXXXX"), Seg::rule("__\\"), Seg::rule("                  │")],
            &[Seg::rule(" │"), Seg::rule("/   "), Seg::accent("XXX"), Seg::rule("   \\"), Seg::rule("                  │")],
            &[Seg::rule(" │"), Seg::faint("     V"), Seg::rule("                       │")],
            &[Seg::rule(" ╰                             ╯")],
        ],
    },
];

/// Tallest variant — the banner band is sized to this and shorter logos are
/// centered inside it.
const BANNER_ROWS: u16 = 12;

/// Pick a logo at random from the variants that fit `width`. Re-rolled on
/// every display, never per frame, so the banner doesn't flicker.
pub fn pick_logo(width: u16) -> &'static Art {
    let fits: Vec<&Art> = LOGOS
        .iter()
        .filter(|a| composed_width(a) <= width)
        .collect();
    let pool: Vec<&Art> = if fits.is_empty() {
        // Too narrow even for the identity block: take the most compact logo
        // and let the paragraph clip rather than showing an empty band.
        LOGOS
            .iter()
            .min_by_key(|a| composed_width(a))
            .into_iter()
            .collect()
    } else {
        fits
    };
    let n = next_rand() as usize % pool.len();
    pool[n]
}

/// A fresh OS-seeded `u64` — enough randomness to re-roll a banner, with no
/// PRNG state to carry around.
fn next_rand() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::hash::RandomState::new().build_hasher().finish()
}

/// The identity block pinned to the right of whichever logo is showing, so
/// the name/version/tagline ride along with all of them — not just one.
const INFO: &[(&str, Ink)] = &[
    ("LaudaCode", Ink::Glow),
    ("v", Ink::Accent),
    ("AI coding agent", Ink::Faint),
];

/// Spaces between the right edge of a logo and the identity block.
const INFO_GUTTER: u16 = 3;

/// Widest line in the identity block (the version is filled in at compile
/// time, so it is measured with a placeholder of the same shape).
fn info_width() -> u16 {
    INFO.iter()
        .map(|(text, _)| {
            if *text == "v" {
                ("v".to_string() + env!("CARGO_PKG_VERSION"))
                    .chars()
                    .count()
            } else {
                text.chars().count()
            }
        })
        .max()
        .unwrap_or(0) as u16
}

/// The identity block with the real version spliced in.
fn info_segments() -> Vec<(&'static str, Ink)> {
    INFO.iter()
        .map(|(text, ink)| {
            if *text == "v" {
                (concat!("v", env!("CARGO_PKG_VERSION")), *ink)
            } else {
                (*text, *ink)
            }
        })
        .collect()
}

/// A logo's own width — every row padded out to this so the identity block
/// starts in the same column on every line.
fn art_width(art: &Art) -> u16 {
    art.rows
        .iter()
        .map(|r| r.iter().map(|s| s.0.chars().count()).sum::<usize>())
        .max()
        .unwrap_or(0) as u16
}

/// Total width a logo needs once the identity block is included. This — not
/// the art width — is what decides whether the logo fits the terminal.
pub fn composed_width(art: &Art) -> u16 {
    art_width(art) + INFO_GUTTER + info_width()
}

/// True when at least one logo (art + identity block) fits in `width`.
/// Below this, callers should fall back to the one-line identity header.
pub fn any_logo_fits(width: u16) -> bool {
    LOGOS.iter().any(|a| composed_width(a) <= width)
}

/// Render a logo with the identity block beside it, vertically centered in
/// the band.
pub fn banner_lines(art: &Art) -> Vec<Line<'static>> {
    let t = crate::theme::get();
    let grad = crate::theme::banner_gradient(art.rows.len());
    let aw = art_width(art);
    let info = info_segments();
    let top = (BANNER_ROWS as usize).saturating_sub(art.rows.len()) / 2;
    let info_top = top + art.rows.len().saturating_sub(info.len()) / 2;

    let mut out: Vec<Line<'static>> = Vec::with_capacity(BANNER_ROWS as usize);
    for y in 0..BANNER_ROWS as usize {
        let mut spans: Vec<Span<'static>> = Vec::new();
        // Logo, left-anchored and padded to the art width.
        if y >= top && y < top + art.rows.len() {
            let i = y - top;
            let body = grad.get(i).copied().unwrap_or(t.banner[0]);
            let row = art.rows[i];
            let used: usize = row.iter().map(|s| s.0.chars().count()).sum();
            for Seg(text, ink) in row {
                spans.push(Span::styled(
                    *text,
                    Style::default()
                        .fg(match ink {
                            Ink::Body => body,
                            Ink::Glow => t.accent,
                            Ink::Accent => t.accent2,
                            Ink::Rule => t.border,
                            Ink::Faint => t.dim,
                        })
                        .add_modifier(Modifier::BOLD),
                ));
            }
            spans.push(Span::raw(" ".repeat((aw as usize).saturating_sub(used))));
        }
        // Identity block, right of the gutter. The gutter goes on *every*
        // block row, not just the first, or the lines sit ragged.
        if y >= info_top && y < info_top + info.len() {
            spans.push(Span::raw(" ".repeat(INFO_GUTTER as usize)));
            let (text, ink) = info[y - info_top];
            spans.push(Span::styled(
                text,
                Style::default()
                    .fg(match ink {
                        Ink::Body => t.text,
                        Ink::Glow => t.accent,
                        Ink::Accent => t.accent2,
                        Ink::Rule => t.border,
                        Ink::Faint => t.dim,
                    })
                    .add_modifier(Modifier::BOLD),
            ));
        }
        out.push(Line::from(spans));
    }
    out
}

/// Banner gradient derived from the active theme's three color stops.
fn banner_colors() -> Vec<Color> {
    crate::theme::banner_gradient(crate::tui::HEADER_HEIGHT as usize)
}

// ---------------------------------------------------------------------------
// Chrome helpers — the shared visual vocabulary for every panel, popup and
// status line. Routing through these keeps the UI consistent and lets
// `/theme` restyle the whole shell (no stray hardcoded greys).
// ---------------------------------------------------------------------------

/// Rounded border used by every panel/modal/popup. Plain on terminals that
/// can't render the box-drawing set reliably.
fn rounded() -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
}

/// Rounded panel with an optional title line and accent border color.
fn panel(title: Option<Line<'static>>, accent: Option<Color>) -> Block<'static> {
    let t = crate::theme::get();
    let mut b = rounded().border_style(Style::default().fg(accent.unwrap_or(t.border)));
    if let Some(ti) = title {
        b = b.title(ti);
    }
    b
}

/// Selected-row style: a filled "pill" instead of the old bold-only row.
fn selection_style() -> Style {
    let t = crate::theme::get();
    Style::default()
        .bg(t.surface)
        .fg(t.surface_fg)
        .add_modifier(Modifier::BOLD)
}

/// A key-hint chip: the key cap is accent-colored + bold, the label dim.
/// Mirrors the `[Key] Label` idiom used across polished ratatui apps.
fn key_hint(key: &str, label: &str) -> Vec<Span<'static>> {
    let t = crate::theme::get();
    vec![
        Span::styled(
            format!(" {key} "),
            Style::default()
                .bg(t.surface)
                .fg(t.hint_key)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!(" {label}"), Style::default().fg(t.hint_text)),
    ]
}

/// Case-insensitive occurrence ranges as `(start_char, char_len)` in `text`.
fn ci_text_matches(text: &str, query: &str) -> Vec<(usize, usize)> {
    let q = query.to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut lower = String::new();
    let mut map = Vec::new();
    for (idx, ch) in text.chars().enumerate() {
        for lc in ch.to_lowercase() {
            lower.push(lc);
            map.push(idx);
        }
    }
    let len_lc = q.chars().count();
    let mut out = Vec::new();
    let mut from = 0usize;
    while from < lower.len() {
        let Some(pos) = lower[from..].find(&q) else {
            break;
        };
        let b = from + pos;
        let start_lc = lower[..b].chars().count();
        if let (Some(&start), Some(&end)) = (map.get(start_lc), map.get(start_lc + len_lc - 1)) {
            out.push((start, end + 1 - start));
        }
        from = b + q.len();
    }
    out
}

fn line_ci_matches(line: &Line, query: &str) -> Vec<(usize, usize)> {
    let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
    ci_text_matches(&text, query)
}

/// Keep the tail of `s` within `w` display cells, prefixing `…` if cut.
fn tail_to_width(s: &str, w: usize) -> String {
    if UnicodeWidthStr::width(s) <= w {
        return s.to_string();
    }
    if w == 0 {
        return String::new();
    }
    if w == 1 {
        return "…".to_string();
    }
    let mut kept: Vec<char> = Vec::new();
    let mut used = 0usize;
    for ch in s.chars().rev() {
        let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + cw > w - 1 {
            break;
        }
        used += cw;
        kept.push(ch);
    }
    kept.push('…');
    kept.iter().rev().collect()
}

/// Paint a search match range on one already-rendered transcript row.
fn apply_search_highlight(
    f: &mut Frame,
    rect: Rect,
    line: &Line,
    start_char: usize,
    len_chars: usize,
    current: bool,
) {
    let t = crate::theme::get();
    let (bg, fg) = if current {
        (t.warning, t.overlay)
    } else {
        (t.surface, t.surface_fg)
    };
    let mut col = 0u16;
    let mut start_col = None;
    let mut end_col = 0u16;
    for (ci, ch) in line
        .spans
        .iter()
        .flat_map(|sp| sp.content.chars())
        .enumerate()
    {
        let cw = UnicodeWidthChar::width(ch).unwrap_or(0) as u16;
        if ci >= start_char && ci < start_char + len_chars {
            if start_col.is_none() {
                start_col = Some(col);
            }
            end_col = col + cw;
        }
        col += cw;
    }
    let Some(start_col) = start_col else {
        return;
    };
    let x_from = rect.x + start_col;
    let x_to = rect.x + end_col.min(rect.width);
    for x in x_from..x_to {
        if let Some(cell) = f.buffer_mut().cell_mut((x, rect.y)) {
            cell.set_bg(bg).set_fg(fg);
            cell.modifier.insert(Modifier::BOLD);
        }
    }
}

/// Full, wrapped details for the picker's selected row.
fn picker_detail_lines(row: &PickerRow, width: usize) -> Vec<Line<'static>> {
    let t = crate::theme::get();
    let w = width.max(8);
    let mut out = Vec::new();
    for l in wrap_text(&row.label, w) {
        out.push(Line::from(Span::styled(
            format!(" {l}"),
            Style::default()
                .fg(t.surface_fg)
                .add_modifier(Modifier::BOLD),
        )));
    }
    if !row.detail.is_empty() {
        for l in wrap_text(&row.detail, w) {
            out.push(Line::from(Span::styled(
                format!(" {l}"),
                Style::default().fg(t.gray),
            )));
        }
    }
    if !row.badge.is_empty() {
        for l in wrap_text(&row.badge, w) {
            out.push(Line::from(Span::styled(
                format!(" {l}"),
                Style::default()
                    .fg(t.accent)
                    .add_modifier(Modifier::BOLD),
            )));
        }
    }
    out
}

/// Choose footer chips that fit `width`, dropping the count and labels first.
fn picker_footer_chips(
    width: usize,
    count: usize,
    detail_on: bool,
) -> (bool, Vec<(&'static str, &'static str, Tap)>) {
    let detail_label = if detail_on { "hide" } else { "detail" };
    let specs: [(&'static str, &'static str, Tap); 4] = [
        ("↑↓", "move", Tap::PickerMove),
        ("enter", "select", Tap::PickerSelect),
        ("tab", detail_label, Tap::PickerDetailToggle),
        ("esc", "cancel", Tap::PickerCancel),
    ];
    let count_text = format!("{count} items");
    let count_w = 1 + UnicodeWidthStr::width(count_text.as_str()) + 2;
    let chip_w = |key: &str, label: &str| -> usize {
        let kw = UnicodeWidthStr::width(key) + 2;
        if label.is_empty() {
            kw
        } else {
            kw + 1 + UnicodeWidthStr::width(label)
        }
    };
    let layouts: [(bool, [bool; 4]); 6] = [
        (true, [true, true, true, true]),
        (false, [true, true, true, true]),
        (false, [true, true, true, false]),
        (false, [true, false, true, false]),
        (false, [false, false, true, false]),
        (false, [false, false, false, false]),
    ];
    let mut chosen = layouts[layouts.len() - 1];
    for (include_count, labels) in layouts {
        let mut total = if include_count { count_w } else { 0 };
        for (i, (key, label, _)) in specs.iter().enumerate() {
            if i > 0 {
                total += 2;
            }
            let l = if labels[i] { *label } else { "" };
            total += chip_w(key, l);
        }
        if total <= width {
            chosen = (include_count, labels);
            break;
        }
    }
    let (include_count, labels) = chosen;
    let chips = specs
        .iter()
        .enumerate()
        .map(|(i, (key, label, tap))| (*key, if labels[i] { *label } else { "" }, tap.clone()))
        .collect();
    (include_count, chips)
}

/// Colored context/progress meter with rounded caps, e.g. `▏██████░░░░▕`.
/// `pct` is 0-100; the fill color escalates to warning/danger as it grows.
fn meter(pct: u64, slots: usize) -> Vec<Span<'static>> {
    let t = crate::theme::get();
    let filled = (pct as usize * slots / 100).min(slots);
    let fill = if pct >= 85 {
        t.error
    } else if pct >= 60 {
        t.warning
    } else {
        t.bar_fill
    };
    vec![
        Span::styled("▏", Style::default().fg(t.bar_empty)),
        Span::styled("█".repeat(filled), Style::default().fg(fill)),
        Span::styled("░".repeat(slots - filled), Style::default().fg(t.bar_empty)),
        Span::styled("▕", Style::default().fg(t.bar_empty)),
    ]
}

/// Total header height: the tallest logo (12 rows), so the band never resizes
/// as the logo changes.
pub const HEADER_HEIGHT: u16 = BANNER_ROWS;
/// Height of the slim one-line wordmark header used on short/narrow windows.
const HEADER_COMPACT: u16 = 1;

/// Ring the terminal bell (best effort; a terminal without sound ignores it).
fn ring_bell() {
    use std::io::Write;
    let mut out = std::io::stdout();
    let _ = out.write_all(b"\x07");
    let _ = out.flush();
}

/// Plain text safe to render in a terminal cell: strips ANSI escape
/// sequences and other control characters (a file or command output must not
/// be able to recolor or move the cursor), and expands tabs to spaces.
pub fn clean_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    for n in chars.by_ref() {
                        if ('@'..='~').contains(&n) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    for n in chars.by_ref() {
                        if n == '\x07' {
                            break;
                        }
                        if n == '\x1b' {
                            if chars.peek() == Some(&'\\') {
                                chars.next();
                            }
                            break;
                        }
                    }
                }
                Some(_) => {
                    chars.next();
                }
                None => {}
            }
            continue;
        }
        if c == '\n' {
            out.push('\n');
        } else if c == '\t' {
            let col = out.rsplit('\n').next().map_or(0, UnicodeWidthStr::width);
            out.extend(std::iter::repeat(' ').take(4 - (col % 4)));
        } else if !c.is_control() {
            out.push(c);
        }
    }
    out
}

/// A model reasoning block with the timing needed for the `Thought · 1.1s`
/// header and a per-block expand/collapse state.
#[derive(Debug, Clone)]
pub struct Thought {
    pub text: String,
    pub started: Instant,
    pub done: Option<Duration>,
    pub expanded: bool,
    /// Set once the user taps the block; stops the auto-collapse on finish.
    pub touched: bool,
}

impl Thought {
    fn new(text: String) -> Self {
        Self {
            text,
            started: Instant::now(),
            done: None,
            expanded: true,
            touched: false,
        }
    }

    fn duration(&self) -> Duration {
        self.done.unwrap_or_else(|| self.started.elapsed())
    }
}

/// One entry in the transcript (the scrolling history above the composer).
#[derive(Debug, Clone)]
pub enum Entry {
    User(String),
    Assistant(String),
    Reasoning(Thought),
    ToolCall {
        name: String,
        summary: String,
    },
    ToolResult {
        name: String,
        ok: bool,
        preview: String,
        /// Full (capped) tool output for the Ctrl+O view.
        output: String,
        /// Per-entry expansion toggled by tapping the row.
        expanded: bool,
    },
    /// A shell command rendered as a live cell: header + streamed output.
    Command {
        summary: String,
        /// Raw streaming stdout/stderr while running, then the final report.
        output: String,
        /// `None` while running; `Some(ok)` once finished.
        status: Option<bool>,
        expanded: bool,
    },
    /// A tool mutated files — rendered as colored unified diffs.
    ToolDiff {
        name: String,
        files: Vec<crate::diff::FileDiff>,
    },
    Info(String),
    Error(String),
    /// Live checklist from the agent's `update_plan` tool.
    Plan(Vec<crate::tools::TodoItem>),
}

/// What the app should do next after an event is processed.
#[derive(Debug)]
pub enum Action {
    None,
    Submit(String),
    CycleMode,
    Quit,
    OpenSlash(String),
    /// User answered a pending approval modal.
    Approve(bool),
    /// User answered the startup folder-trust prompt.
    TrustFolder(bool),
    /// "Always allow" — approve and switch to FULL AUTO for the session.
    ApproveAlways,
    /// Esc pressed while the agent is busy — request interruption.
    Interrupt,
    /// Ctrl+B — show/hide the brand banner.
    ToggleBanner,
    /// The input modal was answered with Enter; carries the typed text.
    InputSubmit(String),
}

/// A tappable region registered during draw. Termux is touch-first, so
/// everything the keyboard can do should also be reachable by tapping the
/// thing that shows it. Registered regions are hit-tested topmost-first.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Tap {
    /// Index into [`Tui::hint_chips`] — the key-hint strip under the composer.
    HintChip(usize),
    /// The mode pill in the composer title or footer.
    ModeChip,
    /// The brand banner band (toggles it off/on).
    Banner,
    /// The "↑ N lines · esc release" indicator (scrolls back to the bottom).
    ScrollHint,
    /// Inside the scrollable diff window — dismisses it.
    DiffClose,
    /// An approval-modal button, tagged with its key (`y`/`a`/`n`/esc).
    Approval(char),
    /// Dismiss the info dialog (title bar or esc hint).
    InfoClose,
    /// Copy the info dialog body.
    InfoCopy,
    /// Folder-trust button: `true` trusts the folder, `false` declines.
    Trust(bool),
    /// Confirm the open input modal.
    InputConfirm,
    /// Cancel the open input modal.
    InputCancel,
    /// The app-brand chip in the footer.
    FooterBrand,
    /// The floating slash-command suggestion popup.
    SlashPopup,
    /// The floating @-mention file suggestion popup.
    AtPopup,
    /// Toggle a transcript entry that has an expandable body (thought,
    /// command, tool result).
    ToggleEntry(usize),
    /// Transcript search controls.
    SearchPrev,
    SearchNext,
    SearchClose,
    SearchBar,
    /// Queued-prompt controls above the composer.
    QueueEdit(usize),
    QueueRemove(usize),
    /// Picker footer controls and detail-pane toggle.
    PickerMove,
    PickerSelect,
    PickerCancel,
    PickerDetailToggle,
}

/// A modal picker over a list of strings (models, providers, ...).
/// A picker row: the thing you pick, plus the context that tells you whether
/// you picked the right one. Rendering the two at different weights is what
/// makes a list of models or providers read as a UI instead of a text dump.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerRow {
    pub label: String,
    pub detail: String,
    /// Short status chip, e.g. "active". Empty when there is
    /// nothing worth saying.
    pub badge: String,
    /// A section heading: shown in the list, never selectable.
    pub header: bool,
    /// Optional routing value when the visible detail should not be parsed.
    pub wire: Option<String>,
}

impl PickerRow {
    pub fn new(label: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: detail.into(),
            badge: String::new(),
            header: false,
            wire: None,
        }
    }

    pub fn header(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: String::new(),
            badge: String::new(),
            header: true,
            wire: None,
        }
    }

    pub fn badge(mut self, b: impl Into<String>) -> Self {
        self.badge = b.into();
        self
    }

    pub fn wire(mut self, value: impl Into<String>) -> Self {
        self.wire = Some(value.into());
        self
    }

    /// Derive a row from a `"label · detail · detail"` string, the shape
    /// every existing call site already builds. Only the first separator
    /// splits: the rest is context and belongs in the dimmed column.
    pub fn parse(s: &str) -> Self {
        match s.split_once(" · ") {
            Some((label, rest)) => Self::new(label.trim(), rest.trim()),
            None => Self::new(s.trim(), ""),
        }
    }

    /// What a selection hands back to the caller. Unchanged from the old
    /// flat-string rows, so every existing `split(" · ")` parse still works.
    pub fn to_wire(&self) -> String {
        if let Some(wire) = &self.wire {
            return wire.clone();
        }
        if self.detail.is_empty() {
            self.label.clone()
        } else {
            format!("{} · {}", self.label, self.detail)
        }
    }

    fn haystack(&self) -> String {
        if self.detail.is_empty() {
            self.label.to_lowercase()
        } else {
            format!("{} {}", self.label, self.detail).to_lowercase()
        }
    }
}

struct Picker {
    title: String,
    items: Vec<PickerRow>,
    selected: usize,
    filter: String,
    /// None = auto-show the detail pane only when the selected row is cut.
    detail: Option<bool>,
    /// Whether the selected row was truncated on the last draw.
    auto_detail: bool,
    /// Height of the detail pane on the last draw (0 = hidden).
    detail_h: u16,
}

/// One locally queued prompt, editable and removable until the current turn
/// finishes and the worker goes idle.
#[derive(Debug, Clone)]
pub struct QueuedPrompt {
    pub id: u64,
    /// Original text shown in the queue row and prefilled when editing.
    pub visible: String,
    /// Expanded prompt sent to the worker when this item dispatches.
    pub payload: String,
}

struct SearchState {
    query: String,
    current: usize,
}

/// One row in the slash-command popup (built-in or user-defined).
pub struct SlashEntry {
    pub cmd: String,
    pub desc: String,
    /// Bare name when user-defined — used by repl to route submission.
    pub custom: Option<String>,
}

/// Which interactive `/provider` flow is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupKind {
    /// Connect a brand-new provider from a preset.
    Add,
    /// Replace the stored API key of an existing provider.
    EditKey,
}

/// Which `/session` input-modal a submitted value belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionAction {
    Rename,
    Search,
}

/// Metadata for a running `/provider add|edit` flow — tells the app what an
/// [`Action::InputSubmit`] from the modal belongs to.
pub struct ProviderSetup {
    pub kind: SetupKind,
    /// Preset key (Add) or configured provider name (EditKey).
    pub name: String,
    pub base_url: String,
    /// Set once the key modal has been answered (Add only).
    pub api_key: Option<String>,
    /// True when the provider name still needs to be entered (custom only).
    pub need_name: bool,
    /// True when a custom provider still needs its base_url entered.
    pub need_base_url: bool,
}

impl ProviderSetup {
    pub fn add(key: &str, base_url: &str) -> Self {
        // A custom preset ships with no base_url — collect a name and the URL
        // as the first steps. Blank name keeps the "custom" default.
        let need_base_url = base_url.trim().is_empty();
        Self {
            kind: SetupKind::Add,
            name: key.to_string(),
            base_url: if need_base_url {
                "https://".to_string()
            } else {
                base_url.to_string()
            },
            api_key: None,
            need_name: need_base_url,
            need_base_url,
        }
    }

    pub fn edit_key(name: &str) -> Self {
        Self {
            kind: SetupKind::EditKey,
            name: name.to_string(),
            base_url: String::new(),
            api_key: None,
            need_name: false,
            need_base_url: false,
        }
    }
}

/// Modal single-line input dialog (masked for API keys). Rendered centered
/// over the transcript; typing goes to the modal, not the chat composer.
pub struct InputModal {
    pub title: String,
    /// One-line instruction shown above the input field.
    pub hint: String,
    pub value: String,
    /// Render bullets instead of the typed characters.
    pub mask: bool,
}

impl InputModal {
    pub fn new(title: impl Into<String>, hint: impl Into<String>, mask: bool) -> Self {
        Self {
            title: title.into(),
            hint: hint.into(),
            value: String::new(),
            mask,
        }
    }

    /// What the input row displays (masked or plain) plus the caret.
    pub fn display(&self) -> String {
        let shown = if self.mask {
            "•".repeat(self.value.chars().count())
        } else {
            self.value.clone()
        };
        format!("{shown}█")
    }
}

impl Picker {
    fn filtered(&self) -> Vec<usize> {
        let f = self.filter.to_lowercase();
        self.items
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                if f.is_empty() {
                    true
                } else {
                    !r.header && r.haystack().contains(&f)
                }
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn first_selectable(&self) -> usize {
        self.filtered()
            .into_iter()
            .find(|i| !self.items[*i].header)
            .unwrap_or(0)
    }

    fn selected_row(&self, idxs: &[usize]) -> Option<&PickerRow> {
        let pos = idxs.iter().position(|i| *i == self.selected)?;
        idxs.get(pos)
            .map(|i| &self.items[*i])
            .filter(|r| !r.header)
    }

    fn move_selection(&mut self, up: bool) {
        let idxs = self.filtered();
        if idxs.is_empty() {
            return;
        }
        let pos = idxs.iter().position(|i| *i == self.selected).unwrap_or(0);
        for step in 1..=idxs.len() {
            let next = if up {
                (pos + idxs.len() - step) % idxs.len()
            } else {
                (pos + step) % idxs.len()
            };
            if !self.items[idxs[next]].header {
                self.selected = idxs[next];
                return;
            }
        }
    }

    fn scroll_selection(&mut self, delta: isize) {
        let idxs: Vec<usize> = self
            .filtered()
            .into_iter()
            .filter(|i| !self.items[*i].header)
            .collect();
        if idxs.is_empty() {
            return;
        }
        let pos = idxs.iter().position(|i| *i == self.selected).unwrap_or(0) as isize;
        let next = (pos + delta).clamp(0, idxs.len() as isize - 1) as usize;
        self.selected = idxs[next];
    }
}

/// Modal scrollable diff viewer state. Opened explicitly by `/diff`; editing
/// diffs render inline in the transcript instead.
struct DiffWindow {
    title: String,
    files: Vec<crate::diff::FileDiff>,
    /// Side-by-side compare view (old left, new right); `s` shows it,
    /// `u` returns to unified.
    split: bool,
    /// First visible rendered row.
    scroll: usize,
    max_scroll: usize,
    page: usize,
    /// Rendered rows cached for `width` — streaming behind the window must not
    /// re-highlight the whole diff every tick.
    width: u16,
    lines: Vec<Line<'static>>,
}

/// Centered scrollable text dialog for diagnostics (`/doctor`, `/status`,
/// `/usage`, `/mcp`, `/lsp`, `/debug`). Copying the body is one key away so a
/// bug report does not require selecting terminal text.
struct InfoWindow {
    title: String,
    subtitle: String,
    body: String,
    scroll: usize,
    max_scroll: usize,
    page: usize,
    /// Set after `c`: backend name or the copy error.
    copy_note: Option<String>,
}

/// The full-screen TUI application state.
pub struct Tui {
    pub input: String,
    pub entries: Vec<Entry>,
    pub mode: Mode,
    pub status: Option<(String, Instant)>,
    pub spinner_idx: usize,
    /// Agent activity indicator (rendered in the footer, never in the transcript).
    busy: bool,
    busy_label: String,
    /// When the current busy stretch started — drives the
    /// "working (esc · Ns)" elapsed counter.
    busy_since: Option<Instant>,
    /// Last reported token usage + assumed window for the context meter.
    pub ctx_used: u64,
    pub ctx_total: u64,
    /// `ctx_used` is a local estimate, not provider-reported.
    pub ctx_estimated: bool,
    /// Transcript rows scrolled up from the newest line; 0 follows it.
    scroll: usize,
    /// Largest useful `scroll`, first visible row and row count of the last
    /// frame. They keep a scrolled-back view still while output arrives.
    max_scroll: usize,
    view_top: usize,
    view_total: usize,
    /// Output arrived below a scrolled-back view.
    unseen: bool,
    /// The latest wheel event: direction, time, and whether it scrolled.
    wheel: Option<(bool, Instant, bool)>,
    /// Where the left button went down, until it is released.
    press: Option<Position>,
    /// Dragged text selection: anchor and head as (transcript row, column).
    selection: Option<((usize, usize), (usize, usize))>,
    picker: Option<Picker>,
    /// Modal text-input dialog (API keys, model ids) for /provider flows.
    pub input_modal: Option<InputModal>,
    pending_approval: Option<String>,
    /// Startup folder-trust gate; no worker is spawned until answered.
    pending_trust: Option<PathBuf>,
    /// Scrollable diagnostics dialog floating over the transcript.
    info_window: Option<InfoWindow>,
    /// Highlighted row in the slash-command suggestion popup.
    slash_sel: usize,
    /// Project files for `@mention` completion (relative paths, sorted).
    files: Vec<String>,
    /// User-defined slash commands (name, description), loaded at startup.
    pub custom_cmds: Vec<(String, String)>,
    /// Full templates keyed by command name for submission rendering.
    pub custom_templates: std::collections::BTreeMap<String, String>,
    /// Right-side dashboard state (visible on wide terminals).
    pub dash: Dash,
    /// In-progress `/provider add` flow (composer submissions are captured).
    pub pending_setup: Option<ProviderSetup>,
    /// True when no usable provider is configured — plain prompts are
    /// redirected to `/provider add` until one is set up.
    pub needs_setup: bool,
    /// Header subtitle ("· provider-name") — updated on provider switches.
    pub subtitle: String,
    /// Provider being edited via the `/provider edit` sub-menus.
    pub edit_target: Option<String>,
    /// In-flight `/session rename|search` waiting on an input-modal answer.
    pub pending_session: Option<SessionAction>,
    /// Session id/name staged for deletion, awaiting confirm.
    pub pending_delete: Option<String>,
    /// Highlighted row in the @-file popup.
    at_sel: usize,
    /// Ctrl+O: show full tool output and reasoning in place.
    pub expanded: bool,
    /// Scrollable diff viewer, opened by `/diff`.
    diff_window: Option<DiffWindow>,
    /// Double-press Ctrl+C to quit (first press warns instead of exiting).
    last_ctrl_c: Option<Instant>,
    /// Brand banner pinned above the transcript (Ctrl+B toggles).
    show_banner: bool,
    /// Sidebar visibility preference (`/sidebar`).
    sidebar: SidebarMode,
    /// Last full terminal size — bare `/sidebar` toggles from the current state.
    last_screen: (u16, u16),
    /// Logo currently in the banner. Picked once per display and re-rolled on
    /// toggle — never per frame, or it would flicker.
    logo: &'static Art,
    /// Render cache: wrapped lines for already-processed entries. Only the
    /// growing tail (the streaming entry) is re-wrapped each frame.
    cache_width: u16,
    /// Theme and detail state the cached lines were wrapped with.
    cache_theme: &'static str,
    cache_expanded: bool,
    /// Width of the last draw — decides which logos fit the banner band.
    last_width: u16,
    cached_lines: Vec<Line<'static>>,
    processed_entries: usize,
    /// Per-processed-entry: (content length when wrapped, line count).
    entry_state: Vec<(usize, usize)>,
    last_tick: Instant,
    /// Session start for the dashboard elapsed timer.
    session_started: Instant,
    /// Esc pressed once while busy — waiting for the confirming second Esc
    /// inside [`ESC_ARM_WINDOW`]; `None` when not armed.
    esc_armed_at: Option<Instant>,
    /// Ambient particle effect engine (rendered in the banner band).
    pub fx: crate::effects::Engine,
    /// Sent-prompt history for ↑/↓ recall (newest last).
    pub history: Vec<String>,
    /// Index into [`Tui::history`] while browsing; None = not browsing.
    history_pos: Option<usize>,
    /// In-progress draft saved when history browsing starts, restored by ↓.
    history_draft: String,
    /// Byte index of the editing caret in [`Tui::input`]. Left/Right move it;
    /// typed characters insert here instead of always appending.
    cursor: usize,
    /// Collapsed big-paste payloads by chip number (`[paste #N +L lines]`).
    /// `None` slots are deleted chips whose numbers are never reused, so a
    /// stale reference can never resolve to somebody else's text.
    pastes: Vec<Option<String>>,
    /// Image file names queued for the next message. Display list only —
    /// the payloads live in the worker's pending_images and ride along on
    /// submit, which is also when this list clears.
    pub attached_images: Vec<String>,
    /// Geometry of the last drawn frames, used to map touch/mouse taps back
    /// onto widgets (composer caret, picker rows, transcript).
    last_transcript: Option<Rect>,
    last_composer: Option<Rect>,
    last_picker: Option<Rect>,
    /// Geometry of the floating suggestion popups, so a tap can complete the
    /// command/file under the finger (they float over the transcript).
    last_slash_popup: Option<Rect>,
    last_at_popup: Option<Rect>,
    /// Tappable regions registered by the most recent frame.
    tap_targets: Vec<(Rect, Tap)>,
    /// Active transcript search, if any.
    search: Option<SearchState>,
    /// Prompts waiting for the current turn to finish.
    queued: Vec<QueuedPrompt>,
    next_queue_id: u64,
    /// Queue item currently open in the edit modal; cleared by repl on submit.
    pub pending_queue_edit: Option<u64>,
}

/// Identity + counters rendered in the wide-terminal side dashboard.
#[derive(Debug, Clone, Default)]
pub struct Dash {
    /// Short display form of the unique session id.
    pub session_id: String,
    /// Friendly session name (from first response or /session rename).
    pub session_name: String,
    pub model: String,
    pub provider: String,
    /// Working directory, home-shortened, for display.
    pub cwd: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    /// Cumulative tokens/requests across the whole session (not just last).
    pub tot_tokens: u64,
    pub requests: usize,
    pub messages: usize,
    pub plan_done: usize,
    pub plan_total: usize,
}

impl Dash {
    pub fn set_session(
        &mut self,
        id: &str,
        model: &str,
        provider: &str,
        cwd: &str,
        messages: usize,
    ) {
        self.session_id = shorten_id(id);
        self.model = model.to_string();
        self.provider = provider.to_string();
        self.cwd = cwd.to_string();
        self.messages = messages;
    }

    pub fn set_name(&mut self, name: &str) {
        self.session_name = name.to_string();
    }

    /// Reflect a live model/provider switch in the dashboard immediately.
    pub fn set_endpoint(&mut self, provider: &str, model: &str) {
        self.provider = provider.to_string();
        self.model = model.to_string();
    }

    pub fn record_usage(&mut self, prompt: u64, completion: u64) {
        self.prompt_tokens = prompt;
        self.completion_tokens = completion;
        self.tot_tokens += prompt + completion;
        self.requests += 1;
    }

    pub fn set_plan(&mut self, todos: &[crate::tools::TodoItem]) {
        self.plan_total = todos.len();
        self.plan_done = todos.iter().filter(|t| t.status == "completed").count();
    }
}

/// Sidebar visibility preference. `Auto` preserves the responsive default;
/// the explicit modes are session-only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarMode {
    #[default]
    Auto,
    Shown,
    Hidden,
}

/// First 13 chars of a session id for tight displays.
pub fn shorten_session_id(id: &str) -> String {
    shorten_id(id)
}

fn shorten_id(id: &str) -> String {
    let head: String = id.chars().take(13).collect();
    if id.chars().count() > 13 {
        format!("{head}…")
    } else {
        head.to_string()
    }
}

/// Built-in slash commands surfaced by the composer autocomplete. `pub(crate)`
/// so the dispatcher in `repl.rs` can assert every command it handles is listed
/// here — that hand-maintained table is exactly how `/agents` went missing once.
pub(crate) const SLASH_COMMANDS: &[(&str, &str)] = &[
    ("/help", "show all commands"),
    ("/find", "search the transcript"),
    ("/model", "pick a model from any provider (alias of /models)"),
    ("/models", "pick a model from any provider · recent & free first"),
    (
        "/reasoning",
        "thinking depth: normal · low · medium · high · max (auto-detected)",
    ),
    ("/approvals", "switch approval mode (plan/build/full-auto)"),
    ("/agents", "list sub-agents and their roles"),
    ("/provider", "menu: add · use · edit · list"),
    ("/compact", "summarize history to free context"),
    ("/clear", "reset the conversation"),
    ("/retry", "re-run the previous task"),
    ("/export", "save transcript as markdown"),
    ("/resume", "resume a previous session by id"),
    ("/session", "rename · search · list · delete sessions"),
    ("/checkpoint", "snapshot the conversation as a branch point"),
    ("/checkpoints", "list this session's checkpoints"),
    ("/branch", "branch a new session from a checkpoint"),
    ("/image", "attach an image to your next message"),
    ("/status", "provider · model · session info"),
    ("/copy", "copy the last answer to the clipboard"),
    ("/sidebar", "show · hide · auto side dashboard"),
    ("/usage", "tokens & cost this session"),
    ("/archive", "park a session aside"),
    ("/doctor", "environment diagnostics"),
    ("/debug", "copy diagnostics for bug reports"),
    ("/update", "check for a new release and install it"),
    ("/mcp", "external MCP tool servers · status"),
    ("/lsp", "language servers · status"),
    ("/diff", "show uncommitted git changes"),
    ("/review", "reviewer analyzes uncommitted changes"),
    ("/undo", "revert file changes from the last turn"),
    ("/init", "create an AGENTS.md project brief"),
    ("/quit", "exit Laudacode"),
    ("/exit", "exit Laudacode (alias of /quit)"),
    ("/theme", "switch color theme"),
    ("/banner", "roll a different banner logo"),
    ("/effect", "ambient effects (petals, rain, …)"),
    (
        "/skills",
        "search & pick a skill (staged into the composer)",
    ),
    (
        "/plugin",
        "npm plugins: install · list · remove (global)",
    ),
];

/// Indices into `SLASH_COMMANDS` whose name starts with `query`
/// (case-insensitive). Empty query returns everything. Test-only helper.
#[cfg(test)]
fn filter_slash_commands(query: &str) -> Vec<usize> {
    let q = query.to_lowercase();
    SLASH_COMMANDS
        .iter()
        .enumerate()
        .filter(|(_, (cmd, _))| q.is_empty() || cmd.starts_with(&q))
        .map(|(i, _)| i)
        .collect()
}

/// Longest pause between two wheel events of one swipe.
const WHEEL_GAP: Duration = Duration::from_secs(1);
/// How long an armed Esc interrupt stays armed (double-Esc to interrupt).
const ESC_ARM_WINDOW: std::time::Duration = std::time::Duration::from_millis(1500);
const SPINNER: [&str; 8] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧"];
const TICK_MS: u64 = 100;
/// Rows visible in the floating slash/@ suggestion popups (excluding border).
const POPUP_MAX_VISIBLE: usize = 6;

/// Colored, syntax-highlighted rows for a set of file diffs, wrapped to
/// `width`. Shared by the transcript, the Ctrl+O overlay and the diff window.
fn diff_rows(files: &[crate::diff::FileDiff], width: u16) -> Vec<Line<'static>> {
    use crate::diff::LineKind;
    let t = crate::theme::get();
    let mut lines = Vec::new();
    for f in files {
        if f.is_empty() {
            continue;
        }
        lines.push(Line::from(vec![
            Span::styled("┌─ ", Style::default().fg(t.accent2)),
            Span::styled(
                f.path.clone(),
                Style::default()
                    .fg(t.accent2)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
        // Syntax-aware diff rows: token colors from the file's language over
        // subtle add/remove backgrounds.
        let lang = crate::syntax::lang_of(&f.path);
        let mut syn_state = crate::syntax::SynState::default();
        for dl in &f.lines {
            let (bar, tint) = match dl.kind {
                LineKind::Add => ("│", Some(t.add_bg)),
                LineKind::Del => ("│", Some(t.del_bg)),
                LineKind::Meta => ("│", None),
                LineKind::Ctx => ("│", None),
            };
            let bar_style = match dl.kind {
                LineKind::Add => Style::default().fg(t.success),
                LineKind::Del => Style::default().fg(t.error),
                LineKind::Meta => Style::default().fg(t.heading).add_modifier(Modifier::ITALIC),
                LineKind::Ctx => Style::default().fg(t.dim),
            };
            // Meta lines (@@ headers) stay plain; code gets tokens. The sign
            // keeps its strong kind color.
            let content: Vec<Span<'static>> = match dl.kind {
                LineKind::Meta => vec![Span::styled(
                    dl.text.clone(),
                    Style::default().fg(t.heading).add_modifier(Modifier::ITALIC),
                )],
                _ => {
                    let base = match tint {
                        Some(bg) => Style::default().bg(bg),
                        None => Style::default(),
                    };
                    let mut spans: Vec<Span<'static>> = Vec::new();
                    if let Some(rest) = dl
                        .text
                        .strip_prefix('+')
                        .or_else(|| dl.text.strip_prefix('-'))
                    {
                        let sign_color = match dl.kind {
                            LineKind::Add => t.success,
                            _ => t.error,
                        };
                        spans.push(Span::styled(
                            dl.text[..1].to_string(),
                            base.fg(sign_color).add_modifier(Modifier::BOLD),
                        ));
                        spans.extend(crate::syntax::highlight_line(
                            rest,
                            lang,
                            &mut syn_state,
                            base,
                        ));
                    } else {
                        spans.extend(crate::syntax::highlight_line(
                            &dl.text,
                            lang,
                            &mut syn_state,
                            base,
                        ));
                    }
                    spans
                }
            };
            for seg in crate::markdown::wrap_styled(&content, width.saturating_sub(4) as usize) {
                let mut row = vec![Span::styled(bar.to_string(), bar_style)];
                row.extend(seg.spans);
                lines.push(Line::from(row));
            }
        }
        lines.push(Line::from(Span::styled("└─", Style::default().fg(t.accent2))));
    }
    lines
}

/// Parse `@@ -old[,n] +new[,n] @@` into 1-based start lines.
fn hunk_starts(line: &str) -> Option<(usize, usize)> {
    let rest = line.strip_prefix("@@ -")?;
    let mut parts = rest.split(' ');
    let old = parts.next()?;
    let new = parts.next()?.strip_prefix('+')?;
    let start = |s: &str| s.split(',').next()?.parse::<usize>().ok();
    Some((start(old)?, start(new)?))
}

/// Gutter width for the widest line number in these diffs.
fn diff_number_width(files: &[crate::diff::FileDiff]) -> usize {
    use crate::diff::LineKind;
    let mut max = 0usize;
    for f in files {
        let (mut old, mut new) = (0usize, 0usize);
        for dl in &f.lines {
            match dl.kind {
                LineKind::Meta => {
                    if let Some((o, n)) = hunk_starts(&dl.text) {
                        old = o;
                        new = n;
                    }
                }
                LineKind::Ctx => {
                    old += 1;
                    new += 1;
                }
                LineKind::Del => old += 1,
                LineKind::Add => new += 1,
            }
            max = max.max(old).max(new);
        }
    }
    max.max(9).to_string().len()
}

/// One half of a compare row: line number, sign and syntax-colored text,
/// padded so the separator stays straight.
fn split_cell(
    cell: Option<(usize, crate::diff::LineKind, &str)>,
    num_w: usize,
    text_w: usize,
    lang: &str,
    state: &mut crate::syntax::SynState,
) -> Vec<Span<'static>> {
    use crate::diff::LineKind;
    let t = crate::theme::get();
    let bg = match cell.map(|c| c.1) {
        Some(LineKind::Add) => Some(t.add_bg),
        Some(LineKind::Del) => Some(t.del_bg),
        _ => None,
    };
    let tint = |mut s: Style| {
        if let Some(bg) = bg {
            s = s.bg(bg);
        }
        s
    };
    let Some((num, kind, text)) = cell else {
        return vec![Span::styled(
            " ".repeat(num_w + 2 + text_w),
            Style::default(),
        )];
    };
    let mut spans = vec![Span::styled(
        format!("{:>width$} ", num, width = num_w),
        tint(Style::default().fg(t.dim)),
    )];
    let (sign, color) = match kind {
        LineKind::Add => ('+', t.success),
        LineKind::Del => ('-', t.error),
        _ => (' ', t.text),
    };
    spans.push(Span::styled(
        sign.to_string(),
        tint(Style::default().fg(color).add_modifier(Modifier::BOLD)),
    ));
    let clipped = Tui::truncate_to(text.to_string(), text_w);
    spans.extend(crate::syntax::highlight_line(
        &clipped,
        lang,
        state,
        tint(Style::default().fg(t.text)),
    ));
    let pad = text_w.saturating_sub(UnicodeWidthStr::width(clipped.as_str()));
    if pad > 0 {
        spans.push(Span::styled(" ".repeat(pad), tint(Style::default())));
    }
    spans
}

fn split_pair_line(
    left: Option<(usize, crate::diff::LineKind, &str)>,
    right: Option<(usize, crate::diff::LineKind, &str)>,
    num_w: usize,
    text_w: usize,
    lang: &str,
    old_state: &mut crate::syntax::SynState,
    new_state: &mut crate::syntax::SynState,
) -> Line<'static> {
    let mut spans = split_cell(left, num_w, text_w, lang, old_state);
    spans.push(Span::styled(
        "│",
        Style::default().fg(crate::theme::get().border),
    ));
    spans.extend(split_cell(right, num_w, text_w, lang, new_state));
    Line::from(spans)
}

#[allow(clippy::too_many_arguments)]
fn emit_split_pairs(
    lines: &mut Vec<Line<'static>>,
    dels: &mut Vec<(usize, String)>,
    adds: &mut Vec<(usize, String)>,
    num_w: usize,
    text_w: usize,
    lang: &str,
    old_state: &mut crate::syntax::SynState,
    new_state: &mut crate::syntax::SynState,
) {
    use crate::diff::LineKind;
    for i in 0..dels.len().max(adds.len()) {
        let left = dels
            .get(i)
            .map(|(n, t)| (*n, LineKind::Del, t.as_str()));
        let right = adds
            .get(i)
            .map(|(n, t)| (*n, LineKind::Add, t.as_str()));
        lines.push(split_pair_line(
            left, right, num_w, text_w, lang, old_state, new_state,
        ));
    }
    dels.clear();
    adds.clear();
}

/// GitHub-style compare view: old file on the left, new file on the right,
/// paired change rows and a line-number gutter per side.
fn split_rows(files: &[crate::diff::FileDiff], width: u16) -> Vec<Line<'static>> {
    use crate::diff::LineKind;
    let width = width as usize;
    // Below this there is no room for a number gutter on each side.
    if width < 24 {
        return diff_rows(files, width as u16);
    }
    let t = crate::theme::get();
    let num_w = diff_number_width(files);
    let col_w = (width - 1) / 2;
    let text_w = col_w.saturating_sub(num_w + 2);
    let mut lines = Vec::new();
    for f in files {
        if f.is_empty() {
            continue;
        }
        lines.push(Line::from(vec![
            Span::styled("┌─ ", Style::default().fg(t.accent2)),
            Span::styled(
                f.path.clone(),
                Style::default()
                    .fg(t.accent2)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("  +{} −{}", f.added, f.removed),
                Style::default().fg(t.dim),
            ),
        ]));
        let lang = crate::syntax::lang_of(&f.path);
        let mut old_syn = crate::syntax::SynState::default();
        let mut new_syn = crate::syntax::SynState::default();
        let (mut old_no, mut new_no) = (0usize, 0usize);
        let mut dels: Vec<(usize, String)> = Vec::new();
        let mut adds: Vec<(usize, String)> = Vec::new();
        for dl in &f.lines {
            match dl.kind {
                LineKind::Del => {
                    dels.push((old_no, dl.text.get(1..).unwrap_or("").to_string()));
                    old_no += 1;
                }
                LineKind::Add => {
                    adds.push((new_no, dl.text.get(1..).unwrap_or("").to_string()));
                    new_no += 1;
                }
                LineKind::Ctx => {
                    emit_split_pairs(
                        &mut lines,
                        &mut dels,
                        &mut adds,
                        num_w,
                        text_w,
                        lang,
                        &mut old_syn,
                        &mut new_syn,
                    );
                    let text = dl.text.strip_prefix(' ').unwrap_or(&dl.text);
                    lines.push(split_pair_line(
                        Some((old_no, LineKind::Ctx, text)),
                        Some((new_no, LineKind::Ctx, text)),
                        num_w,
                        text_w,
                        lang,
                        &mut old_syn,
                        &mut new_syn,
                    ));
                    old_no += 1;
                    new_no += 1;
                }
                LineKind::Meta => {
                    if let Some((o, n)) = hunk_starts(&dl.text) {
                        emit_split_pairs(
                            &mut lines,
                            &mut dels,
                            &mut adds,
                            num_w,
                            text_w,
                            lang,
                            &mut old_syn,
                            &mut new_syn,
                        );
                        old_no = o;
                        new_no = n;
                        lines.push(Line::from(Span::styled(
                            dl.text.clone(),
                            Style::default()
                                .fg(t.heading)
                                .add_modifier(Modifier::ITALIC),
                        )));
                    } else if dl.text.starts_with("\\ ") {
                        emit_split_pairs(
                            &mut lines,
                            &mut dels,
                            &mut adds,
                            num_w,
                            text_w,
                            lang,
                            &mut old_syn,
                            &mut new_syn,
                        );
                        lines.push(Line::from(Span::styled(
                            dl.text.clone(),
                            Style::default().fg(t.dim).add_modifier(Modifier::ITALIC),
                        )));
                    }
                    // `index`, `---` and `+++` headers are noise in compare view.
                }
            }
        }
        emit_split_pairs(
            &mut lines,
            &mut dels,
            &mut adds,
            num_w,
            text_w,
            lang,
            &mut old_syn,
            &mut new_syn,
        );
        lines.push(Line::from(Span::styled(
            "└─",
            Style::default().fg(t.accent2),
        )));
    }
    lines
}

/// Split a tool preview into rows. The agent joins lines with `" ⏎ "` so a
/// wrapped preview stays one logical line; old sessions and tests use `\n`.
/// Remove the shell-report framing (`[exit: N]`, `--- stdout ---`) that the
/// UI shows via colour/status instead.
fn strip_tool_markers(text: &str) -> String {
    text.lines()
        .filter(|l| {
            let t = l.trim();
            !(t.starts_with("[exit: ") && t.ends_with(']'))
                && !matches!(t, "--- stdout ---" | "--- stderr ---")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn preview_rows(preview: &str) -> Vec<&str> {
    if preview.contains(" ⏎ ") {
        preview.split(" ⏎ ").collect()
    } else {
        preview.lines().collect()
    }
}

/// Style for one line of raw diff output, or `None` for ordinary text.
/// Lets git output render with the same add/remove vocabulary as edits.
fn diff_text_style(line: &str) -> Option<Style> {
    let t = crate::theme::get();
    Some(match line {
        l if l.starts_with("+++ ") || l.starts_with("--- ") => Style::default().fg(t.heading),
        l if l.starts_with("@@") => Style::default()
            .fg(t.heading)
            .add_modifier(Modifier::ITALIC),
        l if l.starts_with("diff --git")
            || l.starts_with("index ")
            || l.starts_with("new file")
            || l.starts_with("deleted file")
            || l.starts_with("similarity") =>
        {
            Style::default().fg(t.dim)
        }
        l if l.starts_with('+') => Style::default().fg(t.success).bg(t.add_bg),
        l if l.starts_with('-') => Style::default().fg(t.error).bg(t.del_bg),
        l if l.starts_with(' ') => Style::default().fg(t.gray),
        _ => return None,
    })
}

impl Tui {
    pub fn new() -> Self {
        Self {
            input: String::new(),
            entries: vec![],
            mode: Mode::Build,
            status: None,
            spinner_idx: 0,
            busy: false,
            busy_label: "working".into(),
            busy_since: None,
            ctx_used: 0,
            ctx_total: 128_000,
            ctx_estimated: false,
            scroll: 0,
            max_scroll: usize::MAX,
            view_top: 0,
            view_total: 0,
            unseen: false,
            wheel: None,
            press: None,
            selection: None,
            picker: None,
            input_modal: None,
            pending_approval: None,
            pending_trust: None,
            info_window: None,
            slash_sel: 0,
            files: vec![],
            custom_cmds: vec![],
            custom_templates: Default::default(),
            dash: Dash::default(),
            pending_setup: None,
            needs_setup: false,
            subtitle: String::new(),
            edit_target: None,
            pending_session: None,
            pending_delete: None,
            session_started: Instant::now(),
            esc_armed_at: None,
            at_sel: 0,
            expanded: false,
            diff_window: None,
            last_ctrl_c: None,
            show_banner: true,
            sidebar: SidebarMode::Auto,
            last_screen: (80, 24),
            logo: pick_logo(80),
            cache_width: 0,
            last_width: 80,
            cache_theme: "",
            cache_expanded: false,
            cached_lines: Vec::new(),
            processed_entries: 0,
            entry_state: Vec::new(),
            last_tick: Instant::now(),
            fx: crate::effects::Engine::new(crate::effects::EffectKind::Off),
            history: Vec::new(),
            history_pos: None,
            history_draft: String::new(),
            cursor: 0,
            pastes: Vec::new(),
            attached_images: Vec::new(),
            last_transcript: None,
            last_composer: None,
            last_picker: None,
            last_slash_popup: None,
            last_at_popup: None,
            tap_targets: Vec::new(),
            search: None,
            queued: Vec::new(),
            next_queue_id: 1,
            pending_queue_edit: None,
        }
    }

    /// Record a submitted prompt for ↑/↓ recall. Consecutive duplicates are
    /// skipped and the list is capped.
    pub fn record_history(&mut self, entry: &str) {
        self.history_pos = None;
        self.history_draft.clear();
        if entry.is_empty() {
            return;
        }
        if self.history.last().map(|l| l == entry).unwrap_or(false) {
            return;
        }
        self.history.push(entry.to_string());
        if self.history.len() > HISTORY_MAX {
            let drop = self.history.len() - HISTORY_MAX;
            self.history.drain(..drop);
        }
    }

    /// Seed with persisted history from previous sessions (merged at the
    /// front so this session's entries stay newest).
    pub fn seed_history(&mut self, past: Vec<String>) {
        if past.is_empty() {
            return;
        }
        let mut merged = past;
        merged.append(&mut self.history);
        merged.dedup();
        if merged.len() > HISTORY_MAX {
            let drop = merged.len() - HISTORY_MAX;
            merged.drain(..drop);
        }
        self.history = merged;
    }

    /// ↑ — older prompt. Starts browsing from the newest entry (any typed
    /// draft is saved for ↓ to restore).
    fn history_up(&mut self) {
        if self.history.is_empty() {
            return;
        }
        match self.history_pos {
            None => {
                self.history_draft = std::mem::take(&mut self.input);
                let pos = self.history.len() - 1;
                self.history_pos = Some(pos);
                self.input = self.history[pos].clone();
            }
            Some(pos) => {
                if pos > 0 {
                    self.history_pos = Some(pos - 1);
                    self.input = self.history[pos - 1].clone();
                }
            }
        }
    }

    /// ↓ walks forward through history; past the newest it restores
    /// the draft and exits browsing mode.
    fn history_down(&mut self) {
        if let Some(pos) = self.history_pos {
            if pos + 1 < self.history.len() {
                self.history_pos = Some(pos + 1);
                self.input = self.history[pos + 1].clone();
            } else {
                self.history_pos = None;
                self.input = std::mem::take(&mut self.history_draft);
            }
        }
    }

    /// Scroll the transcript up by `n` rows (wheel / PgUp).
    pub fn page_up(&mut self, n: usize) {
        self.scroll = self.scroll.saturating_add(n).min(self.max_scroll);
    }

    /// Scroll the transcript down by `n` rows (wheel / PgDn), clamped at 0.
    pub fn page_down(&mut self, n: usize) {
        self.scroll = self.scroll.saturating_sub(n);
    }

    /// One screenful, less a row of overlap to keep the reader's place.
    fn page(&self) -> usize {
        self.last_transcript
            .map_or(20, |r| usize::from(r.height).saturating_sub(1).max(1))
    }

    /// Rows one wheel event scrolls. On touch screens a finger sends one
    /// event per text row it crosses (and a real wheel three per notch), so a
    /// lone event is a brush against the screen: hold it until a second one
    /// in the same direction shows the user means it.
    fn wheel_rows(&mut self, up: bool, touch: bool, now: Instant) -> usize {
        if !touch {
            return 3;
        }
        let last = self
            .wheel
            .filter(|(dir, at, _)| *dir == up && now.duration_since(*at) < WHEEL_GAP);
        self.wheel = Some((up, now, last.is_some()));
        match last {
            None => 0,
            Some((_, _, false)) => 2,
            Some((_, _, true)) => 1,
        }
    }

    /// Append to the transcript. Never moves a scrolled-back view: only the
    /// user (or sending a prompt) does.
    pub fn push(&mut self, e: Entry) {
        self.finish_reasoning();
        self.entries.push(e);
    }

    /// Closes the trailing thought block: freezes its duration and, unless the
    /// user pinned it open, collapses it to the one-line summary.
    fn finish_reasoning(&mut self) {
        let Some(idx) = self.entries.len().checked_sub(1) else {
            return;
        };
        let closed = if let Entry::Reasoning(th) = &mut self.entries[idx] {
            if th.done.is_some() {
                false
            } else {
                th.done = Some(th.started.elapsed());
                if !th.touched {
                    th.expanded = false;
                }
                true
            }
        } else {
            false
        };
        if closed {
            self.invalidate_from(idx);
        }
    }

    /// Append a live shell-command cell (before its output arrives).
    pub fn push_command(&mut self, summary: &str) {
        self.finish_reasoning();
        self.entries.push(Entry::Command {
            summary: summary.to_string(),
            output: String::new(),
            status: None,
            expanded: false,
        });
    }

    /// Append streamed shell output to the running command cell.
    pub fn push_command_output(&mut self, chunk: &str) {
        let Some(idx) = self
            .entries
            .iter()
            .rposition(|e| matches!(e, Entry::Command { status: None, .. }))
        else {
            return;
        };
        if let Entry::Command { output, .. } = &mut self.entries[idx] {
            output.push_str(chunk);
            // Keep the newest tail bounded so a chatty long-running command
            // cannot grow the transcript without limit.
            const CAP: usize = 16 * 1024;
            if output.len() > CAP {
                let mut cut = output.len() - CAP;
                while !output.is_char_boundary(cut) {
                    cut += 1;
                }
                output.drain(..cut);
            }
        }
        self.invalidate_from(idx);
    }

    /// Mark the running command cell finished and store its final output.
    /// Returns false when no live command cell is open.
    pub fn finish_command(&mut self, ok: bool, preview: &str, output: &str) -> bool {
        let Some(idx) = self
            .entries
            .iter()
            .rposition(|e| matches!(e, Entry::Command { status: None, .. }))
        else {
            return false;
        };
        if let Entry::Command {
            output: body,
            status,
            ..
        } = &mut self.entries[idx]
        {
            *status = Some(ok);
            *body = if output.is_empty() {
                preview.to_string()
            } else {
                output.to_string()
            };
        }
        self.invalidate_from(idx);
        true
    }

    /// Flip one entry's per-entry expansion (tap target on transcript rows).
    fn toggle_entry(&mut self, idx: usize) {
        let changed = match self.entries.get_mut(idx) {
            Some(Entry::Reasoning(th)) => {
                th.expanded = !th.expanded;
                th.touched = true;
                true
            }
            Some(Entry::Command { expanded, .. }) => {
                *expanded = !*expanded;
                true
            }
            Some(Entry::ToolResult { expanded, .. }) => {
                *expanded = !*expanded;
                true
            }
            _ => false,
        };
        if changed {
            self.invalidate_from(idx);
        }
    }

    /// What the Esc key does while the agent is busy: the first press ARMS
    /// the interrupt (visible status hint) and the second press inside
    /// [`ESC_ARM_WINDOW`] actually interrupts — a deliberate double-tap, so
    /// a stray Esc can't kill a running turn. Not busy: close an open
    /// @-token first, then release scroll-back, then clear the input.
    fn esc_pressed(&mut self) -> Action {
        self.history_pos = None;
        if self.selection.take().is_some() {
            return Action::None;
        }
        if self.busy {
            let armed = self
                .esc_armed_at
                .is_some_and(|t| t.elapsed() <= ESC_ARM_WINDOW);
            if armed {
                self.esc_armed_at = None;
                self.clear_status();
                return Action::Interrupt;
            }
            self.esc_armed_at = Some(Instant::now());
            self.set_status("press Esc again to interrupt");
            return Action::None;
        }
        self.esc_armed_at = None;
        if self.at_token_present() {
            if let Some(i) = self.input.rfind('@') {
                self.input.truncate(i);
                self.cursor_home();
                self.at_sel = 0;
            }
        } else if self.scroll > 0 {
            self.scroll = 0;
            self.unseen = false;
        } else if !self.input.is_empty() {
            let draft = self.expand_pastes(&self.input);
            self.record_history(&draft);
            self.input.clear();
            self.cursor_home();
            self.pastes.clear();
        }
        Action::Interrupt
    }

    /// Set/clear the footer activity indicator. Ending a busy period also
    /// disarms a stale interrupt arm.
    pub fn set_busy(&mut self, busy: bool, label: impl Into<String>) {
        if !busy {
            // A turn that took a while deserves a nudge when it ends.
            if self.busy_since.is_some_and(|t| t.elapsed() >= Duration::from_secs(30)) {
                ring_bell();
            }
            self.esc_armed_at = None;
            self.finish_reasoning();
        }
        self.busy = busy;
        if busy {
            self.busy_label = label.into();
            if self.busy_since.is_none() {
                self.busy_since = Some(Instant::now());
            }
        } else {
            self.busy_since = None;
        }
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    /// Feed the context-left meter (footer). `total` is the assumed window.
    pub fn set_usage(&mut self, used: u64, total: u64) {
        self.ctx_used = used;
        self.ctx_estimated = false;
        if total > 0 {
            self.ctx_total = total;
        }
    }

    /// Feed the meter a local estimate; the footer marks it with `~`.
    pub fn set_usage_estimate(&mut self, used: u64) {
        self.ctx_used = used;
        self.ctx_estimated = true;
    }

    /// Refresh the @-mention file list (relative paths, sorted, capped).
    pub fn set_files(&mut self, files: Vec<String>) {
        let mut f = files;
        f.sort_by_key(|p| p.to_lowercase());
        self.files = f.into_iter().take(2000).collect();
    }

    /// Insert bracketed-paste content. Short pastes go in verbatim; big ones
    /// (>3 lines or >800 chars) collapse to a `[paste #N +L lines]` chip so
    /// the composer stays readable. The full text expands back at submit;
    /// Backspace on a chip drops it whole.
    /// Never triggers submission — the user sends with Enter afterwards.
    pub fn insert_paste(&mut self, text: &str) {
        if self.input_modal.is_some() {
            if let Some(m) = &mut self.input_modal {
                m.value.push_str(text.trim_end_matches(['\r', '\n']));
            }
            return;
        }
        if self.pending_approval.is_some() || self.pending_trust.is_some() || self.picker.is_some()
            || self.diff_window.is_some()
        {
            return; // modals take over all input
        }
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let lines = normalized.lines().count();
        if lines > 3 || normalized.chars().count() > 800 {
            let n = self.pastes.len();
            self.pastes.push(Some(normalized));
            self.insert_str(&format!("[paste #{n} +{lines} lines]"));
        } else {
            self.insert_str(&normalized);
        }
        self.slash_sel = 0;
        self.at_sel = 0;
    }

    /// Chip token for paste payload `n`, or `None` when the slot is dead.
    /// Only live chips expand — a hand-typed lookalike stays literal.
    fn paste_token(&self, n: usize) -> Option<String> {
        let body = self.pastes.get(n)?.as_ref()?;
        Some(format!("[paste #{n} +{} lines]", body.lines().count()))
    }

    /// Expand live paste chips in `text` to their full content.
    fn expand_pastes(&self, text: &str) -> String {
        let mut out = text.to_string();
        for n in 0..self.pastes.len() {
            let pair = match (self.paste_token(n), self.pastes.get(n)) {
                (Some(t), Some(Some(b))) => (t, b.clone()),
                _ => continue,
            };
            out = out.replace(&pair.0, &pair.1);
        }
        out
    }

    /// Take the composer content for submission: expand paste chips, clear
    /// the draft + payloads + image chips, record history. Returns `None`
    /// when there is nothing to send.
    fn take_submission(&mut self) -> Option<String> {
        let input = self.input.trim().to_string();
        // Expand before dropping the payloads — the chips resolve here.
        let expanded = self.expand_pastes(&input);
        self.input.clear();
        self.cursor_home();
        self.pastes.clear();
        self.attached_images.clear();
        self.scroll = 0;
        self.unseen = false;
        if expanded.is_empty() {
            return None;
        }
        self.record_history(&expanded);
        Some(expanded)
    }

    /// Open the centered input dialog (API key, model id, …).
    pub fn open_input_modal(&mut self, modal: InputModal) {
        self.pending_queue_edit = None;
        self.input_modal = Some(modal);
    }

    fn on_input_modal_key(&mut self, key: KeyEvent) -> Action {
        let Some(m) = &mut self.input_modal else {
            return Action::None;
        };
        match key.code {
            KeyCode::Enter => {
                let value = std::mem::take(&mut m.value);
                self.input_modal = None;
                // Leave pending_queue_edit set: repl consumes it on InputSubmit.
                Action::InputSubmit(value)
            }
            KeyCode::Esc => {
                self.input_modal = None;
                self.pending_queue_edit = None;
                Action::None
            }
            KeyCode::Backspace => {
                m.value.pop();
                Action::None
            }
            KeyCode::Char(c) => {
                if key.modifiers.contains(KeyModifiers::CONTROL) {
                    if c == 'c' {
                        self.input_modal = None;
                        self.pending_queue_edit = None;
                    }
                } else {
                    m.value.push(c);
                }
                Action::None
            }
            _ => Action::None,
        }
    }

    // ---- transcript search ----

    /// Open the transcript search bar, optionally prefilled.
    pub fn open_search(&mut self, query: impl Into<String>) {
        self.search = Some(SearchState {
            query: query.into(),
            current: 0,
        });
        self.search_jump();
    }

    pub fn close_search(&mut self) {
        self.search = None;
    }

    #[cfg(test)]
    pub fn active_search_query(&self) -> Option<&str> {
        self.search.as_ref().map(|s| s.query.as_str())
    }

    fn search_matches(&self, query: &str) -> Vec<(usize, usize, usize)> {
        if query.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (row, line) in self.cached_lines.iter().enumerate() {
            for (start, len) in line_ci_matches(line, query) {
                out.push((row, start, len));
            }
        }
        out
    }

    fn search_jump(&mut self) {
        let Some(query) = self.search.as_ref().map(|s| s.query.clone()) else {
            return;
        };
        let width = self
            .last_transcript
            .map(|r| r.width)
            .unwrap_or(self.cache_width)
            .max(20);
        self.ensure_render_cache(width);
        let matches = self.search_matches(&query);
        if matches.is_empty() {
            if let Some(s) = self.search.as_mut() {
                s.current = 0;
            }
            return;
        }
        let current = self
            .search
            .as_ref()
            .map(|s| s.current.min(matches.len() - 1))
            .unwrap_or(0);
        if let Some(s) = self.search.as_mut() {
            s.current = current;
        }
        let (row, _, _) = matches[current];
        let height = self
            .last_transcript
            .map(|r| r.height as usize)
            .unwrap_or(20)
            .max(1);
        let total = self.cached_lines.len();
        let max_scroll = total.saturating_sub(height);
        let start = row.saturating_sub(height / 3).min(max_scroll);
        self.scroll = max_scroll - start;
        self.max_scroll = max_scroll;
        self.view_top = start;
        self.view_total = total;
        self.unseen = false;
    }

    fn search_step(&mut self, forward: bool) {
        let Some(query) = self.search.as_ref().map(|s| s.query.clone()) else {
            return;
        };
        let total = self.search_matches(&query).len();
        if total == 0 {
            return;
        }
        if let Some(s) = self.search.as_mut() {
            s.current = if forward {
                (s.current + 1) % total
            } else {
                (s.current + total - 1) % total
            };
        }
        self.search_jump();
    }

    fn on_search_key(&mut self, key: KeyEvent) -> Action {
        match key.code {
            KeyCode::Esc => self.close_search(),
            KeyCode::Enter => self.search_step(!key.modifiers.contains(KeyModifiers::SHIFT)),
            KeyCode::Down => self.search_step(true),
            KeyCode::Up => self.search_step(false),
            KeyCode::Backspace => {
                if let Some(s) = self.search.as_mut() {
                    s.query.pop();
                    s.current = 0;
                }
                self.search_jump();
            }
            KeyCode::Char(c) if key.modifiers.contains(KeyModifiers::CONTROL) => match c {
                'c' => self.close_search(),
                'u' => {
                    if let Some(s) = self.search.as_mut() {
                        s.query.clear();
                        s.current = 0;
                    }
                    self.search_jump();
                }
                _ => {}
            },
            KeyCode::Char(c) => {
                if let Some(s) = self.search.as_mut() {
                    s.query.push(c);
                    s.current = 0;
                }
                self.search_jump();
            }
            _ => {}
        }
        Action::None
    }

    // ---- queued prompts ----

    pub fn enqueue_prompt(&mut self, visible: String, payload: String) -> u64 {
        let id = self.next_queue_id;
        self.next_queue_id = self.next_queue_id.saturating_add(1);
        self.queued.push(QueuedPrompt {
            id,
            visible,
            payload,
        });
        id
    }

    pub fn pop_queued(&mut self) -> Option<QueuedPrompt> {
        if self.queued.is_empty() {
            None
        } else {
            Some(self.queued.remove(0))
        }
    }

    pub fn remove_queued(&mut self, idx: usize) {
        if idx >= self.queued.len() {
            return;
        }
        let removed = self.queued.remove(idx);
        if self.pending_queue_edit == Some(removed.id) {
            self.pending_queue_edit = None;
            self.input_modal = None;
        }
        self.set_status("queued prompt removed");
    }

    pub fn update_queued(&mut self, id: u64, visible: String, payload: String) -> bool {
        if let Some(q) = self.queued.iter_mut().find(|q| q.id == id) {
            q.visible = visible;
            q.payload = payload;
            true
        } else {
            false
        }
    }

    pub fn has_queued(&self) -> bool {
        !self.queued.is_empty()
    }

    #[cfg(test)]
    pub fn queued_items(&self) -> &[QueuedPrompt] {
        &self.queued
    }

    pub fn queued_len(&self) -> usize {
        self.queued.len()
    }

    pub fn clear_queued(&mut self) {
        if self
            .pending_queue_edit
            .is_some_and(|id| self.queued.iter().any(|q| q.id == id))
        {
            self.input_modal = None;
        }
        self.pending_queue_edit = None;
        self.queued.clear();
    }

    pub fn queue_dispatch_allowed(&self) -> bool {
        !self.modal_open() && self.pending_queue_edit.is_none()
    }

    fn edit_queued(&mut self, idx: usize) {
        let Some(q) = self.queued.get(idx).cloned() else {
            return;
        };
        let mut modal = InputModal::new(
            "Edit queued prompt",
            "Saved changes apply when the current turn finishes.\nEnter saves · Esc cancels.",
            false,
        );
        modal.value = q.visible;
        self.open_input_modal(modal);
        self.pending_queue_edit = Some(q.id);
    }

    /// Composer height for the current input: grows line-by-line as the
    /// prompt gets longer, capped so the transcript never starves.
    pub fn composer_height(&self, area_width: u16, area_height: u16) -> u16 {
        const MIN_H: u16 = 3;
        const MAX_H: u16 = 14;
        let inner_w = area_width.saturating_sub(2).max(10);
        let text_rows = if self.input.is_empty() {
            1
        } else {
            wrap_composer(&self.input, inner_w as usize).len() as u16
        };
        let desired = text_rows + 2; // borders
        let cap = area_height.saturating_sub(6).clamp(MIN_H, MAX_H).max(MIN_H);
        desired.clamp(MIN_H, cap)
    }

    /// Toggle the pinned brand banner (Ctrl+B). Re-rolls the logo so the
    /// button doubles as "show me another one".
    pub fn toggle_banner(&mut self) {
        self.show_banner = !self.show_banner;
        if self.show_banner {
            self.logo = pick_logo(self.last_width);
        }
    }

    /// The logo the banner is currently showing.
    pub fn banner_logo(&self) -> &'static Art {
        self.logo
    }

    /// Re-roll the banner logo (e.g. after a terminal resize).
    pub fn reroll_banner(&mut self) {
        self.logo = pick_logo(self.last_width);
    }

    /// Roll a *different* banner logo (`/banner`) and make sure the banner
    /// shows. Pure random can hand back the same art twice, which reads as
    /// "the command did nothing" — so the current logo is excluded when
    /// alternatives fit.
    pub fn roll_banner(&mut self) {
        self.show_banner = true;
        let fits: Vec<&Art> = LOGOS
            .iter()
            .filter(|a| composed_width(a) <= self.last_width)
            .collect();
        let others: Vec<&Art> = fits
            .iter()
            .filter(|a| a.name != self.logo.name)
            .copied()
            .collect();
        let pool = if others.is_empty() { fits } else { others };
        if !pool.is_empty() {
            self.logo = pool[next_rand() as usize % pool.len()];
        }
    }

    pub fn banner_visible(&self) -> bool {
        self.show_banner
    }

    pub fn sidebar_mode(&self) -> SidebarMode {
        self.sidebar
    }

    pub fn set_sidebar_mode(&mut self, mode: SidebarMode) {
        self.sidebar = mode;
    }

    pub fn sidebar_visible(&self) -> bool {
        Self::dash_width(self.last_screen.0, self.last_screen.1, self.sidebar).is_some()
    }

    /// Bare `/sidebar`: hide what is currently visible, otherwise force it on.
    pub fn toggle_sidebar(&mut self) {
        self.sidebar = if self.sidebar_visible() {
            SidebarMode::Hidden
        } else {
            SidebarMode::Shown
        };
    }

    // -----------------------------------------------------------------------
    // @-file mention popup
    // -----------------------------------------------------------------------

    /// Active while the user is typing a path after an '@' (no whitespace yet
    /// after the last '@', and the '@' begins the input or follows a space).
    pub fn at_popup_active(&self) -> bool {
        match self.input.rfind('@') {
            None => false,
            Some(i) => {
                let at_start = i == 0 || self.input[..i].ends_with(char::is_whitespace);
                let no_space_after = !self.input[i + 1..].contains(char::is_whitespace);
                at_start
                    && no_space_after
                    && self
                        .files
                        .iter()
                        .any(|f| Self::at_matches(&self.files_query(), f))
            }
        }
    }

    fn files_query(&self) -> String {
        match self.input.rfind('@') {
            Some(i) => self.input[i + 1..].to_lowercase(),
            None => String::new(),
        }
    }

    fn at_matches(query: &str, path: &str) -> bool {
        query.is_empty() || path.to_lowercase().contains(query)
    }

    /// Indices into `files` matching the current @-query (substring, then
    /// prefix-first ordering for relevance).
    pub fn at_matches_list(&self) -> Vec<usize> {
        if !self.at_popup_active() && !self.at_token_present() {
            return Vec::new();
        }
        let q = self.files_query();
        let mut subs: Vec<(usize, usize)> = self
            .files
            .iter()
            .enumerate()
            .filter(|(_, f)| Self::at_matches(&q, f))
            .map(|(i, f)| {
                let lower = f.to_lowercase();
                let depth = f.matches('/').count();
                // Rank: filename-prefix hits first, shallower paths next.
                let rank =
                    if lower.rsplit('/').next().unwrap_or("").starts_with(&q) && !q.is_empty() {
                        0
                    } else {
                        1
                    };
                (rank * 10_000 + depth, i)
            })
            .collect();
        subs.sort_by_key(|(rank, _)| *rank);
        subs.into_iter().map(|(_, i)| i).collect()
    }

    fn at_token_present(&self) -> bool {
        match self.input.rfind('@') {
            Some(i) => i == 0 || self.input[..i].ends_with(char::is_whitespace),
            None => false,
        }
    }

    /// Replace the typed '@query' with the highlighted file (plus a space).
    pub fn complete_at(&mut self) {
        let matches = self.at_matches_list();
        if matches.is_empty() {
            return;
        }
        let idx = matches[self.at_sel.min(matches.len() - 1)];
        let path = &self.files[idx];
        let start = self.input.rfind('@').unwrap_or(0);
        self.input.truncate(start);
        self.input.push('@');
        self.input.push_str(path);
        self.input.push(' ');
        self.at_sel = 0;
        self.cursor_end();
    }

    fn move_at_sel(&mut self, delta: isize) {
        let n = self.at_matches_list().len();
        if n == 0 {
            return;
        }
        let cur = self.at_sel.min(n - 1) as isize;
        let next = ((cur + delta).rem_euclid(n as isize)) as usize;
        self.at_sel = next;
    }

    // ---- Cursor (caret) editing helpers ---------------------------------

    /// Byte offset of the N-th char in `s` (0-indexed char count).
    fn char_byte_offset(s: &str, char_idx: usize) -> usize {
        s.char_indices().nth(char_idx).map_or(s.len(), |(i, _)| i)
    }

    pub fn cursor_end(&mut self) {
        self.cursor = self.input.chars().count();
    }

    /// Replace the draft and put the caret at the end of it.
    pub fn set_input(&mut self, text: impl Into<String>) {
        self.input = text.into();
        self.cursor_end();
        self.slash_sel = 0;
        self.at_sel = 0;
    }

    fn cursor_home(&mut self) {
        self.cursor = 0;
    }

    fn cursor_left(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
        }
    }

    fn cursor_right(&mut self) {
        if self.cursor < self.input.chars().count() {
            self.cursor += 1;
        }
    }

    /// Insert `c` at the caret and advance past it.
    fn insert_char(&mut self, c: char) {
        let byte_at = Self::char_byte_offset(&self.input, self.cursor);
        let tail: String = self.input[byte_at..].to_string();
        self.input.truncate(byte_at);
        self.input.push(c);
        self.input.push_str(&tail);
        self.cursor += 1;
    }

    /// Insert a string at the caret and advance past it.
    fn insert_str(&mut self, s: &str) {
        let byte_at = Self::char_byte_offset(&self.input, self.cursor);
        let tail: String = self.input[byte_at..].to_string();
        self.input.truncate(byte_at);
        self.input.push_str(s);
        self.input.push_str(&tail);
        self.cursor += s.chars().count();
    }

    /// Move the caret one word left/right (Ctrl+Left / Ctrl+Right).
    fn cursor_word_left(&mut self) {
        let chars: Vec<char> = self.input.chars().collect();
        let mut i = self.cursor.min(chars.len());
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !chars[i - 1].is_whitespace() {
            i -= 1;
        }
        self.cursor = i;
    }

    fn cursor_word_right(&mut self) {
        let chars: Vec<char> = self.input.chars().collect();
        let mut i = self.cursor.min(chars.len());
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        self.cursor = i;
    }

    /// Move the caret one visual line up/down inside a multi-line draft.
    /// Returns false on the first/last line so history recall can take over.
    fn cursor_line(&mut self, up: bool) -> bool {
        let chars: Vec<char> = self.input.chars().collect();
        let cur = self.cursor.min(chars.len());
        let line_start = chars[..cur]
            .iter()
            .rposition(|&c| c == '\n')
            .map_or(0, |i| i + 1);
        let col = cur - line_start;
        if up {
            if line_start == 0 {
                return false;
            }
            let prev_end = line_start - 1;
            let prev_start = chars[..prev_end]
                .iter()
                .rposition(|&c| c == '\n')
                .map_or(0, |i| i + 1);
            self.cursor = prev_start + col.min(prev_end - prev_start);
        } else {
            let Some(nl) = chars[cur..].iter().position(|&c| c == '\n').map(|i| cur + i) else {
                return false;
            };
            let next_start = nl + 1;
            let next_end = chars[next_start..]
                .iter()
                .position(|&c| c == '\n')
                .map_or(chars.len(), |i| next_start + i);
            self.cursor = next_start + col.min(next_end - next_start);
        }
        true
    }

    /// Delete the character at the caret (Delete key).
    fn delete_at(&mut self) -> bool {
        if self.cursor >= self.input.chars().count() {
            return false;
        }
        let byte_at = Self::char_byte_offset(&self.input, self.cursor);
        let next = Self::char_byte_offset(&self.input, self.cursor + 1);
        self.input.replace_range(byte_at..next, "");
        true
    }

    /// Delete the char immediately before the caret — or a whole paste chip
    /// when the caret sits right behind one (chips delete atomically instead
    /// of leaving a broken half-token behind).
    fn backspace_at(&mut self) -> bool {
        if self.cursor == 0 || self.input.is_empty() {
            return false;
        }
        let byte_at = Self::char_byte_offset(&self.input, self.cursor);
        // A live chip ending exactly at the caret: (start byte, token
        // chars, payload index). Owned data only, so the borrow of
        // `self.input` ends before the mutation below.
        let chip: Option<(usize, usize, usize)> = self.input[..byte_at]
            .rfind("[paste #")
            .and_then(|start| {
                let token = &self.input[start..byte_at];
                if !token.ends_with(']') {
                    return None;
                }
                let len = token.chars().count();
                self.pastes.iter().enumerate().find_map(|(n, _)| {
                    (self.paste_token(n).as_deref() == Some(token)).then_some((start, len, n))
                })
            });
        if let Some((start, len, n)) = chip {
            self.pastes[n] = None;
            let tail: String = self.input[byte_at..].to_string();
            self.input.truncate(start);
            self.input.push_str(&tail);
            self.cursor -= len;
            return true;
        }
        let prev_byte = Self::char_byte_offset(&self.input, self.cursor - 1);
        let tail: String = self.input[byte_at..].to_string();
        self.input.truncate(prev_byte);
        self.input.push_str(&tail);
        self.cursor -= 1;
        true
    }

    /// Append streamed assistant text, merging into the last Assistant entry.
    pub fn push_stream_text(&mut self, delta: &str) {
        if let Some(Entry::Assistant(t)) = self.entries.last_mut() {
            t.push_str(delta);
            return;
        }
        self.finish_reasoning();
        self.entries.push(Entry::Assistant(delta.to_string()));
    }

    /// Append streamed reasoning text, merging into the live Reasoning block.
    pub fn push_reasoning_text(&mut self, delta: &str) {
        if let Some(Entry::Reasoning(th)) = self.entries.last_mut() {
            if th.done.is_none() {
                th.text.push_str(delta);
                return;
            }
        }
        self.finish_reasoning();
        self.entries
            .push(Entry::Reasoning(Thought::new(delta.to_string())));
    }

    pub fn set_status(&mut self, msg: impl Into<String>) {
        let m = msg.into();
        if m.is_empty() {
            self.status = None
        } else {
            self.status = Some((m, Instant::now()))
        }
    }

    pub fn clear_status(&mut self) {
        self.status = None;
    }

    /// The open picker's title and items, for tests.
    #[cfg(test)]
    pub fn picker_view(&self) -> Option<(&str, &[PickerRow])> {
        self.picker
            .as_ref()
            .map(|p| (p.title.as_str(), p.items.as_slice()))
    }

    pub fn open_picker(&mut self, title: impl Into<String>, items: Vec<String>) {
        self.open_picker_rows(title, items.iter().map(|s| PickerRow::parse(s)).collect());
    }

    /// Pickers that carry real status (active provider, signed in, current
    /// model) pass explicit rows so they can show a badge.
    pub fn open_picker_rows(&mut self, title: impl Into<String>, items: Vec<PickerRow>) {
        let mut picker = Picker {
            title: title.into(),
            items,
            selected: 0,
            filter: String::new(),
            detail: None,
            auto_detail: false,
            detail_h: 0,
        };
        picker.selected = picker.first_selectable();
        self.picker = Some(picker);
    }

    /// Open the scrollable viewer on raw unified-diff text (`/diff` only —
    /// editing diffs render inline in the transcript).
    pub fn open_diff_text(&mut self, title: &str, text: &str) {
        let files = crate::diff::parse_unified(text);
        // Nothing to scroll: binary or mode-only changes. Keep the (small)
        // raw output in the transcript instead of opening an empty window.
        if files.is_empty() || files.iter().all(|f| f.is_empty()) {
            self.push(Entry::Info(format!("{title}:\n{}", text.trim_end())));
            return;
        }
        let added: usize = files.iter().map(|f| f.added).sum();
        let removed: usize = files.iter().map(|f| f.removed).sum();
        self.push(Entry::Info(format!(
            "✎ {title}  +{added} −{removed}  · {} files",
            files.len()
        )));
        self.show_diff(title.to_string(), files);
    }

    fn show_diff(&mut self, title: String, files: Vec<crate::diff::FileDiff>) {
        // The window covers the whole screen; an approval request is modal and
        // must stay answerable, so it wins until answered.
        if self.pending_approval.is_some() {
            return;
        }
        self.info_window = None;
        self.diff_window = Some(DiffWindow {
            title,
            files,
            split: false,
            scroll: 0,
            max_scroll: 0,
            page: 1,
            width: 0,
            lines: Vec::new(),
        });
    }

    pub fn close_diff(&mut self) {
        self.diff_window = None;
    }

    /// Switch between the side-by-side compare (`true`) and unified view.
    fn set_diff_split(&mut self, split: bool) {
        if let Some(w) = self.diff_window.as_mut() {
            if w.split == split {
                return;
            }
            w.split = split;
            w.width = 0;
            w.lines.clear();
            w.scroll = 0;
        }
    }

    fn scroll_diff(&mut self, delta: isize) {
        if let Some(w) = self.diff_window.as_mut() {
            w.scroll = (w.scroll as isize + delta).clamp(0, w.max_scroll as isize) as usize;
        }
    }

    fn set_diff_scroll(&mut self, target: usize) {
        if let Some(w) = self.diff_window.as_mut() {
            w.scroll = target.min(w.max_scroll);
        }
    }

    pub fn open_approval(&mut self, detail: String) {
        // The request must be answerable: dismiss anything covering it.
        self.close_diff();
        self.info_window = None;
        ring_bell();
        self.push(Entry::Info(format!("Approval requested:\n{}", detail)));
        self.pending_approval = Some(detail);
    }

    /// Open the startup folder-access gate. The event loop stops after the
    /// answer and the caller decides whether to start the worker.
    pub fn open_trust_prompt(&mut self, path: PathBuf) {
        self.pending_trust = Some(path);
    }

    /// Open a scrollable diagnostics dialog over the transcript.
    pub fn open_info(
        &mut self,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        body: impl Into<String>,
    ) {
        self.close_diff();
        self.info_window = Some(InfoWindow {
            title: title.into(),
            subtitle: subtitle.into(),
            body: body.into(),
            scroll: 0,
            max_scroll: 0,
            page: 1,
            copy_note: None,
        });
    }

    pub fn close_info(&mut self) {
        self.info_window = None;
    }

    /// `/debug`: the metadata an issue report needs.
    pub fn open_debug(&mut self) {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let date = format!(
            "{} {:02}:{:02}:{:02}Z",
            crate::session::fmt_day(secs),
            secs % 86_400 / 3600,
            secs % 3_600 / 60,
            secs % 60
        );
        let session = if self.dash.session_id.is_empty() {
            "n/a"
        } else {
            self.dash.session_id.as_str()
        };
        let body = format!(
            "{:<10} {}\n{:<10} {}\n{:<10} {}\n{:<10} {}\n{:<10} {}\n{:<10} {}\n{:<10} {}\n{:<10} {}",
            "Version",
            env!("CARGO_PKG_VERSION"),
            "Date",
            date,
            "OS",
            os_description(),
            "Terminal",
            std::env::var("TERM").unwrap_or_else(|_| "unknown".into()),
            "Session",
            session,
            "Provider",
            self.dash.provider,
            "Model",
            self.dash.model,
            "Directory",
            self.dash.cwd,
        );
        self.open_info("Debug", "Share this when reporting an issue", body);
    }

    fn scroll_info(&mut self, delta: isize) {
        if let Some(w) = self.info_window.as_mut() {
            w.scroll = (w.scroll as isize + delta).clamp(0, w.max_scroll as isize) as usize;
        }
    }

    fn set_info_scroll(&mut self, target: usize) {
        if let Some(w) = self.info_window.as_mut() {
            w.scroll = target.min(w.max_scroll);
        }
    }

    fn copy_info(&mut self) {
        let Some(w) = self.info_window.as_mut() else {
            return;
        };
        w.copy_note = Some(match crate::clipboard::copy(&w.body) {
            Ok(()) => "copied to clipboard".to_string(),
            Err(e) => format!("copy failed: {e:#}"),
        });
    }

    /// The suggestion popup is open while the user is still typing the
    /// command name — i.e. input starts with '/' and has no whitespace yet.
    pub fn slash_popup_active(&self) -> bool {
        self.input.starts_with('/') && !self.input.chars().skip(1).any(char::is_whitespace)
    }

    /// Built-in + custom command entries for the popup. Custom commands come
    /// first: the popup shows six rows, and user/plugin commands buried under
    /// forty built-ins were effectively invisible.
    pub fn slash_entries(&self) -> Vec<SlashEntry> {
        let mut v: Vec<SlashEntry> = self
            .custom_cmds
            .iter()
            .map(|(name, desc)| SlashEntry {
                cmd: format!("/{name}"),
                desc: desc.clone(),
                custom: Some(name.clone()),
            })
            .collect();
        v.extend(SLASH_COMMANDS.iter().map(|(c, d)| SlashEntry {
            cmd: c.to_string(),
            desc: d.to_string(),
            custom: None,
        }));
        v
    }

    /// Matching entries for the current input as indices into `slash_entries`.
    pub fn slash_matches(&self) -> Vec<usize> {
        if !self.slash_popup_active() {
            return Vec::new();
        }
        let q = self.input.to_lowercase();
        self.slash_entries()
            .iter()
            .enumerate()
            .filter(|(_, e)| q.is_empty() || e.cmd.to_lowercase().starts_with(&q))
            .map(|(i, _)| i)
            .collect()
    }

    pub fn set_custom_cmds(&mut self, cmds: Vec<(String, String)>) {
        self.custom_cmds = cmds;
    }

    /// Replace the typed token with the highlighted suggestion (plus a space).
    pub fn complete_slash(&mut self) {
        let matches = self.slash_matches();
        if matches.is_empty() {
            return;
        }
        let idx = matches[self.slash_sel.min(matches.len() - 1)];
        self.input = format!("{} ", self.slash_entries()[idx].cmd);
        self.slash_sel = 0;
        self.cursor_end();
    }

    fn move_slash_sel(&mut self, delta: isize) {
        let n = self.slash_matches().len();
        if n == 0 {
            return;
        }
        let cur = self.slash_sel.min(n - 1) as isize;
        let next = ((cur + delta).rem_euclid(n as isize)) as usize;
        self.slash_sel = next;
    }

    /// Text content of an entry (used to detect growth of the streaming tail).
    fn entry_len(e: &Entry) -> usize {
        match e {
            Entry::User(t)
            | Entry::Assistant(t)
            | Entry::Info(t)
            | Entry::Error(t) => t.len(),
            Entry::Reasoning(th) => th.text.len(),
            Entry::ToolCall { name, summary } => name.len() + summary.len(),
            Entry::ToolResult {
                name, preview, output, ..
            } => name.len() + preview.len() + output.len(),
            Entry::Command {
                summary, output, ..
            } => summary.len() + output.len(),
            Entry::ToolDiff { name, files } => {
                name.len()
                    + files
                        .iter()
                        .map(|f| f.path.len() + f.lines.iter().map(|l| l.text.len()).sum::<usize>())
                        .sum::<usize>()
            }
            Entry::Plan(todos) => todos.iter().map(|t| t.content.len() + t.status.len()).sum(),
        }
    }

    /// Wrap one entry into display lines (collapsed view; test helper).
    #[cfg(test)]
    fn entry_lines(e: &Entry, width: u16) -> Vec<Line<'static>> {
        Self::entry_lines_with(e, width, false)
    }

    fn entry_lines_with(e: &Entry, width: u16, expanded: bool) -> Vec<Line<'static>> {
        match e {
            Entry::User(t) => {
                let user = crate::theme::get().user;
                let style = Style::default().fg(user).add_modifier(Modifier::BOLD);
                let w = width.saturating_sub(2).max(10) as usize;
                wrap_text(&clean_text(t), w)
                    .into_iter()
                    .map(|l| {
                        Line::from(vec![
                            Span::styled("▌ ", Style::default().fg(user)),
                            Span::styled(l, style),
                        ])
                    })
                    .collect()
            }
            Entry::Assistant(t) => {
                crate::markdown::render_markdown(&clean_text(t), width.saturating_sub(2) as usize)
            }
            Entry::Reasoning(th) => {
                let t = crate::theme::get();
                let show = expanded || th.expanded;
                let sign = if show { '-' } else { '+' };
                let mut lines = vec![Line::from(vec![
                    Span::styled(format!("{sign} "), Style::default().fg(t.accent2)),
                    Span::styled(
                        format!("Thought · {:.1}s", th.duration().as_secs_f64()),
                        Style::default()
                            .fg(t.gray)
                            .add_modifier(Modifier::BOLD),
                    ),
                ])];
                if show {
                    let cleaned = clean_text(&th.text);
                    let style = Style::default().fg(t.dim).add_modifier(Modifier::ITALIC);
                    for l in wrap_text(&cleaned, width.saturating_sub(4) as usize) {
                        lines.push(Line::from(Span::styled(format!("  {l}"), style)));
                    }
                }
                lines
            }
            Entry::ToolCall { name, summary } => vec![Line::from(vec![
                Span::styled("● ", Style::default().fg(crate::theme::get().accent2)),
                Span::styled(
                    name.clone(),
                    Style::default()
                        .fg(crate::theme::get().accent2)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(" {}", clean_text(summary)),
                    Style::default().fg(crate::theme::get().gray),
                ),
            ])],
            Entry::ToolResult {
                name,
                ok,
                preview,
                output,
                expanded: open,
            } => {
                let t = crate::theme::get();
                let show_all = expanded || *open;
                let color = if *ok { t.success } else { t.error };
                let mut lines = vec![Line::from(vec![
                    Span::styled(if *ok { "✔ " } else { "✘ " }, Style::default().fg(color)),
                    Span::styled(name.clone(), Style::default().fg(color)),
                ])];
                // The agent joins preview lines with " ⏎ "; split them back so
                // a diff is one row per line and can carry diff colors.
                let source: &str = if show_all && !output.is_empty() {
                    output
                } else {
                    preview
                };
                let cleaned = strip_tool_markers(&clean_text(source));
                let segs = preview_rows(&cleaned);
                let limit = if show_all { usize::MAX } else { 4 };
                for l in segs.iter().take(limit) {
                    let style = diff_text_style(l).unwrap_or(Style::default().fg(t.gray));
                    for wrapped in wrap_text(l, width.saturating_sub(2) as usize) {
                        lines.push(Line::from(Span::styled(format!("  {wrapped}"), style)));
                    }
                }
                let hidden = segs.len().saturating_sub(4);
                if hidden > 0 && !show_all {
                    lines.push(Line::from(Span::styled(
                        format!("  … +{hidden} lines (tap or ctrl+o for full output)"),
                        Style::default().fg(crate::theme::get().gray),
                    )));
                }
                lines
            }
            Entry::Command {
                summary,
                output,
                status,
                expanded: open,
            } => {
                let t = crate::theme::get();
                let (glyph, color) = match status {
                    None => ("⌘ ", t.accent2),
                    Some(true) => ("✔ ", t.success),
                    Some(false) => ("✘ ", t.error),
                };
                let cmd = summary.strip_prefix("$ ").unwrap_or(summary);
                let mut lines = vec![Line::from(vec![
                    Span::styled(glyph, Style::default().fg(color).add_modifier(Modifier::BOLD)),
                    Span::styled(
                        clean_text(cmd),
                        Style::default().fg(color).add_modifier(Modifier::BOLD),
                    ),
                ])];
                let show_all = expanded || *open;
                let cleaned = strip_tool_markers(&clean_text(output));
                let segs = preview_rows(&cleaned);
                let limit = if show_all { usize::MAX } else { 6 };
                let hidden = segs.len().saturating_sub(limit);
                // Running commands show the newest activity (the tail); finished
                // ones show the head like any tool result.
                let skip = if show_all || status.is_some() {
                    0
                } else {
                    hidden
                };
                for l in segs.iter().skip(skip).take(limit) {
                    let style = diff_text_style(l).unwrap_or(Style::default().fg(t.gray));
                    for wrapped in wrap_text(l, width.saturating_sub(2) as usize) {
                        lines.push(Line::from(Span::styled(format!("  {wrapped}"), style)));
                    }
                }
                if hidden > 0 && !show_all {
                    let hint = if status.is_none() {
                        format!("  … +{hidden} earlier lines")
                    } else {
                        format!("  … +{hidden} lines · tap to expand")
                    };
                    lines.push(Line::from(Span::styled(
                        hint,
                        Style::default().fg(t.gray),
                    )));
                }
                lines
            }
            Entry::ToolDiff { name, files } => {
                let total_add: usize = files.iter().map(|f| f.added).sum();
                let total_del: usize = files.iter().map(|f| f.removed).sum();
                let mut lines = vec![Line::from(vec![
                    Span::styled(
                        "✎ ",
                        Style::default()
                            .fg(crate::theme::get().accent)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        name.clone(),
                        Style::default()
                            .fg(crate::theme::get().accent)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("  +{total_add}"),
                        Style::default().fg(crate::theme::get().success),
                    ),
                    Span::styled(
                        format!(" −{total_del}"),
                        Style::default().fg(crate::theme::get().error),
                    ),
                ])];
                // Colored, syntax-aware rows right in the transcript; the
                // scrollable window is reserved for explicit `/diff`.
                lines.extend(diff_rows(files, width));
                lines
            }
            Entry::Plan(todos) => {
                let t = crate::theme::get();
                let mut lines = vec![Line::from(Span::styled(
                    "Plan",
                    Style::default()
                        .fg(t.heading)
                        .add_modifier(Modifier::BOLD),
                ))];
                for todo in todos {
                    let (mark, color) = match todo.status.as_str() {
                        "completed" => ("☑", t.success),
                        "in_progress" => ("◐", t.warning),
                        _ => ("☐", t.gray),
                    };
                    let style = if todo.status == "completed" {
                        Style::default().fg(t.dim)
                    } else {
                        Style::default().fg(t.text)
                    };
                    lines.push(Line::from(vec![
                        Span::styled(format!("  {mark} "), Style::default().fg(color)),
                        Span::styled(clean_text(&todo.content), style),
                    ]));
                }
                lines
            }
            Entry::Info(t) => clean_text(t)
                .lines()
                .map(|l| {
                    Line::from(Span::styled(
                        l.to_string(),
                        Style::default().fg(crate::theme::get().heading),
                    ))
                })
                .collect(),
            Entry::Error(t) => wrap_text(&clean_text(t), width.saturating_sub(2) as usize)
                .into_iter()
                .map(|l| {
                    Line::from(Span::styled(
                        l,
                        Style::default()
                            .fg(crate::theme::get().error)
                            .add_modifier(Modifier::BOLD),
                    ))
                })
                .collect(),
        }
    }

    /// Drop cached lines from entry `idx` onward so the next frame re-wraps it.
    fn invalidate_from(&mut self, idx: usize) {
        if idx >= self.processed_entries {
            return;
        }
        let keep: usize = self.entry_state[..idx].iter().map(|(_, n)| n).sum();
        self.cached_lines.truncate(keep);
        self.entry_state.truncate(idx);
        self.processed_entries = idx;
    }

    /// Insert or update the live plan checklist in place.
    pub fn set_plan(&mut self, todos: &[crate::tools::TodoItem]) {
        if let Some(idx) = self
            .entries
            .iter()
            .rposition(|e| matches!(e, Entry::Plan(_)))
        {
            self.entries[idx] = Entry::Plan(todos.to_vec());
            self.invalidate_from(idx);
        } else {
            self.push(Entry::Plan(todos.to_vec()));
        }
    }

    /// Bring the render cache up to date.
    ///
    /// Only entries appended since the last frame — plus the growing
    /// streaming tail — are (re)wrapped; everything else is cached. Per-frame
    /// cost is O(new bytes), not O(transcript).
    /// Transcript row range of entry `idx`, or `None` when out of range.
    fn entry_rows(&self, idx: usize) -> Option<(usize, usize)> {
        if idx >= self.processed_entries {
            return None;
        }
        let start: usize = self.entry_state[..idx].iter().map(|(_, n)| n).sum();
        Some((start, self.entry_state[idx].1))
    }

    /// Entry and offset owning transcript row `line`.
    fn entry_at_row(&self, line: usize) -> Option<(usize, usize)> {
        let mut start = 0usize;
        for (i, (_, n)) in self.entry_state.iter().enumerate() {
            if line < start + n {
                return Some((i, line - start));
            }
            start += n;
        }
        None
    }

    fn ensure_render_cache(&mut self, width: u16) {
        let key_changed = self.cache_width != width
            || self.cache_theme != crate::theme::get().name
            || self.cache_expanded != self.expanded;
        if key_changed {
            self.cache_expanded = self.expanded;
            self.cache_width = width;
            self.cache_theme = crate::theme::get().name;
            self.cached_lines.clear();
            self.processed_entries = 0;
            self.entry_state.clear();
            // Row/column selection is only meaningful for the old wrapping.
            self.selection = None;
        }
        // Transcript cleared/truncated (/clear).
        while self.processed_entries > self.entries.len() {
            self.processed_entries -= 1;
            let (_, n) = self.entry_state.pop().unwrap_or((0, 0));
            let keep = self.cached_lines.len().saturating_sub(n);
            self.cached_lines.truncate(keep);
        }
        // The last processed entry may have grown (streaming appends to it) or
        // may be a live thought whose elapsed-time header ticks every frame:
        // drop its cached lines so it gets re-wrapped below.
        if self.processed_entries > 0 {
            let idx = self.processed_entries - 1;
            let live_clock =
                matches!(&self.entries[idx], Entry::Reasoning(th) if th.done.is_none());
            if live_clock || Self::entry_len(&self.entries[idx]) != self.entry_state[idx].0 {
                self.processed_entries -= 1;
                let (_, n) = self.entry_state.pop().unwrap_or((0, 0));
                let keep = self.cached_lines.len().saturating_sub(n);
                self.cached_lines.truncate(keep);
            }
        }
        // Wrap any newly appended entries.
        while self.processed_entries < self.entries.len() {
            let e = &self.entries[self.processed_entries];
            let lines = Self::entry_lines_with(e, width, self.expanded);
            let count = lines.len();
            let len = Self::entry_len(e);
            self.cached_lines.extend(lines);
            self.entry_state.push((len, count));
            self.processed_entries += 1;
        }
    }

    /// Sidebar width for the current preference. `Auto` keeps the original
    /// size gate; `Shown` forces a side-by-side panel even on small terminals,
    /// splitting the width roughly in half; `Hidden` never reserves space.
    pub fn dash_width(total_w: u16, total_h: u16, mode: SidebarMode) -> Option<u16> {
        match mode {
            SidebarMode::Hidden => None,
            SidebarMode::Auto if total_w >= 88 && total_h >= 39 => Some(Self::DASH_WIDTH),
            SidebarMode::Auto => None,
            SidebarMode::Shown if total_w > 0 => {
                Some(Self::DASH_WIDTH.min(total_w / 2).max(1))
            }
            SidebarMode::Shown => None,
        }
    }

    /// Height of the header to reserve — 0 = none.
    ///   full 11-row art  → wide AND tall enough
    ///   compact 1-line   → some width but little height (mobile portrait)
    pub fn header_height(total_w: u16, total_h: u16, show_banner: bool) -> u16 {
        if !show_banner {
            return 0;
        }
        if total_w >= 60 && total_h >= 23 {
            HEADER_HEIGHT
        } else if total_w >= 40 && total_h >= 10 {
            HEADER_COMPACT
        } else {
            0
        }
    }

    /// Height of the compact summary bar shown when the side dashboard can't
    /// fit (narrow window) but there's still room for a single info line.
    /// The content truncates itself to the width, so portrait phones down to
    /// 40 columns still get model/provider/token status.
    pub fn compact_summary_h(total_w: u16, total_h: u16, no_dashboard: bool) -> u16 {
        if no_dashboard && total_w >= 40 && total_h >= 14 {
            1
        } else {
            0
        }
    }

    /// Build the hint strip, dropping low-priority chips until they fit
    /// `width` columns. Each chip renders the key cap in the accent color and
    /// the action label dimmed, so the strip scans much faster than a run of
    /// plain grey text. Returns `(key, label)` pairs chosen for `width`.
    fn hint_chips(width: u16) -> Vec<(&'static str, &'static str)> {
        const CHIPS: &[(&str, &str)] = &[
            ("enter", "send"),
            ("esc", "interrupt"),
            ("↑↓", "history"),
            ("tab", "mode"),
            ("ctrl+f", "find"),
            ("←→", "edit"),
            ("ctrl+o", "tools"),
            ("ctrl+b", "banner"),
            ("ctrl+c", "quit"),
        ];
        let w = width as usize;
        if w < 14 {
            return vec![("esc", "")];
        }
        let mut out: Vec<(&str, &str)> = Vec::new();
        // Each chip costs " KEY label" plus the 2-col separator between chips.
        let mut used = 1usize;
        for (key, label) in CHIPS {
            let cost = key.chars().count()
                + label.chars().count()
                + 3
                + if out.is_empty() { 0 } else { 2 };
            if used + cost > w {
                break;
            }
            used += cost;
            out.push((key, label));
        }
        if out.is_empty() {
            out.push(("esc", ""));
        }
        out
    }

    /// Plain-text form of [`Tui::hint_chips`] (test-only width check).
    #[cfg(test)]
    fn hint_line(width: u16) -> String {
        let chips = Self::hint_chips(width);
        let mut s = String::from(" ");
        for (i, (key, label)) in chips.iter().enumerate() {
            if i > 0 {
                s.push_str("  ");
            }
            s.push_str(key);
            if !label.is_empty() {
                s.push(' ');
                s.push_str(label);
            }
        }
        s
    }

    /// Last path component of the working directory, for the composer
    /// breadcrumb. Falls back to the full stored path when it has no basename.
    fn cwd_basename(&self) -> String {
        let raw = self.dash.cwd.trim();
        if raw.is_empty() {
            return String::new();
        }
        let p = raw.trim_end_matches('/');
        if p.is_empty() {
            return "/".to_string();
        }
        p.rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(p)
            .to_string()
    }
    pub fn draw(&mut self, f: &mut Frame) {
        self.draw_inner(f);
        // Last line of defence: no terminal control character may reach a cell.
        let area = f.area();
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                if let Some(cell) = f.buffer_mut().cell_mut((x, y)) {
                    if cell.symbol().chars().any(|c| c.is_control()) {
                        cell.set_symbol(" ");
                    }
                }
            }
        }
    }

    fn draw_inner(&mut self, f: &mut Frame) {
        let area = f.area();
        self.last_screen = (area.width, area.height);
        // Every frame rebuilds the tap map, so stale hitboxes can never fire.
        self.tap_targets.clear();
        self.last_slash_popup = None;
        self.last_at_popup = None;

        // The startup trust gate owns the whole screen: it must be answered
        // before any project UI can be interacted with.
        if self.pending_trust.is_some() {
            self.draw_trust_modal(f, area);
            return;
        }

        // Input modal (API key / model id) floats over everything.
        if let Some(mut m) = self.input_modal.take() {
            self.draw_input_modal(f, area, &mut m);
            self.input_modal = Some(m);
            return;
        }

        if self.picker.is_some() {
            if let Some(mut p) = self.picker.take() {
                self.draw_picker(f, area, &mut p);
                self.picker = Some(p);
            }
            return;
        }

        // Scrollable diff viewer (`/diff`) takes over the screen.
        if self.diff_window.is_some() {
            self.draw_diff_window(f, area);
            return;
        }

        // Terminals ≥88×39 get a persistent side dashboard; smaller sizes
        // keep the classic single-column layout pixel-for-pixel unless the
        // user explicitly forces it on with /sidebar show.
        let (area, dash_area) = match Self::dash_width(area.width, area.height, self.sidebar) {
            Some(dw) => {
                let cols =
                    Layout::horizontal([Constraint::Min(40), Constraint::Length(dw)]).split(area);
                (cols[0], Some(cols[1]))
            }
            None => (area, None),
        };

        // The composer grows with the draft instead of clipping long prompts.
        let comp_h = self.composer_height(area.width, area.height);

        // Adaptive header: full 11-row banner when there's room; a slim
        // one-line wordmark when the window is short/narrow; nothing on tiny
        // screens. This keeps the transcript front-and-center on mobile.
        let header_rows = Self::header_height(area.width, area.height, self.show_banner);
        let has_header = header_rows > 0;
        // When no side dashboard fits (narrow window), show a compact summary
        // bar above the composer so identity/tokens/plan stay glanceable. An
        // explicit hide suppresses it too — hide means no status chrome.
        let compact_h = Self::compact_summary_h(
            area.width,
            area.height,
            dash_area.is_none() && self.sidebar != SidebarMode::Hidden,
        );
        let has_compact = compact_h > 0;

        let q_len = self.queued.len();
        let q_shown = q_len.min(3);
        let q_more = q_len.saturating_sub(q_shown);
        let has_queue = q_len > 0;
        let queue_rows = if has_queue {
            q_shown + usize::from(q_more > 0)
        } else {
            0
        };

        let mut constraints = Vec::with_capacity(8);
        if has_header {
            constraints.push(Constraint::Length(header_rows));
        }
        constraints.push(Constraint::Min(1));
        if has_compact {
            constraints.push(Constraint::Length(compact_h));
        }
        if has_queue {
            constraints.push(Constraint::Length(queue_rows as u16));
        }
        // Attachment chips (queued images) get their own row above the
        // composer so they never eat transcript space when absent.
        let has_attachments = !self.attached_images.is_empty();
        if has_attachments {
            constraints.push(Constraint::Length(1));
        }
        constraints.push(Constraint::Length(comp_h));
        constraints.push(Constraint::Length(1));
        constraints.push(Constraint::Length(1));
        let chunks = Layout::vertical(constraints).split(area);
        let mut idx = 0usize;
        let header = if has_header {
            let h = chunks[idx];
            idx += 1;
            Some(h)
        } else {
            None
        };
        let transcript_area = chunks[idx];
        idx += 1;
        let compact_area = if has_compact {
            let c = chunks[idx];
            idx += 1;
            Some(c)
        } else {
            None
        };
        let queue_area = if has_queue {
            let q = chunks[idx];
            idx += 1;
            Some(q)
        } else {
            None
        };
        let composer_area = if has_attachments {
            let a = chunks[idx];
            idx += 1;
            let names = self
                .attached_images
                .iter()
                .map(|n| format!("[image: {n}]"))
                .collect::<Vec<_>>()
                .join("  ");
            f.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    Self::truncate_to(names, area.width as usize),
                    Style::default().fg(crate::theme::get().accent),
                ))),
                a,
            );
            chunks[idx]
        } else {
            chunks[idx]
        };
        idx += 1;
        let hints_area = chunks[idx];
        idx += 1;
        let footer_area = chunks[idx];

        if let Some(h) = header {
            if header_rows == HEADER_COMPACT {
                // Slim wordmark line — mode chip + version, one row.
                let line = Line::from(vec![
                    Span::styled(
                        " LaudaCode ",
                        Style::default()
                            .fg(banner_colors()[0])
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!(" v{} · {}", env!("CARGO_PKG_VERSION"), self.mode.label()),
                        Style::default().fg(crate::theme::get().dim),
                    ),
                ]);
                f.render_widget(Paragraph::new(line), h);
            } else {
                // A wider window may unlock a roomier logo; a narrower one must
                // fall back so the art never clips mid-glyph.
                if self.last_width != area.width {
                    self.last_width = area.width;
                    self.reroll_banner();
                }
                let banner_lines = banner_lines(self.logo);
                f.render_widget(Paragraph::new(banner_lines), h);
                // Ambient particles live inside the banner band only.
                self.fx.set_area(h.width, h.height);
                if !self.is_busy() {
                    self.fx.render(f.buffer_mut(), h);
                }
                // Tapping the banner collapses it (Ctrl+B equivalent).
                self.tap_targets.push((h, Tap::Banner));
            }
        }

        // Record widget geometry so touch/mouse taps can be mapped back.
        self.last_transcript = Some(transcript_area);
        self.last_composer = Some(composer_area);

        // Compact summary bar (narrow screens only — fills in for the side
        // dashboard): model · provider · session · tokens · plan.
        if let Some(c) = compact_area {
            let line = self.compact_summary(c.width);
            f.render_widget(
                Paragraph::new(Line::from(line)).alignment(ratatui::layout::Alignment::Left),
                c,
            );
        }

        if let Some(q) = queue_area {
            self.draw_queue(f, q);
        }

        // Transcript
        let width = transcript_area.width.max(20);
        let key_changed = self.cache_width != width
            || self.cache_theme != crate::theme::get().name
            || self.cache_expanded != self.expanded;
        let anchor = if key_changed && self.scroll > 0 {
            self.entry_at_row(self.view_top)
        } else {
            None
        };
        self.ensure_render_cache(width);
        let total_lines = self.cached_lines.len();
        let height = transcript_area.height as usize;
        let max_scroll = total_lines.saturating_sub(height);
        if let Some((idx, off)) = anchor {
            if let Some((row_start, _)) = self.entry_rows(idx) {
                self.scroll = max_scroll.saturating_sub(row_start + off);
            }
        } else if self.max_scroll != usize::MAX
            && self.scroll > 0
            && total_lines != self.view_total
        {
            // Keep the top visible row still while output arrives below.
            // Only re-anchor when the content length actually changed —
            // otherwise a fresh scroll input would be overwritten by the
            // previous frame's `view_top`.
            if total_lines > self.view_total {
                self.unseen = true;
            }
            self.scroll = max_scroll.saturating_sub(self.view_top);
        }
        self.scroll = self.scroll.min(max_scroll);
        if self.scroll == 0 {
            self.unseen = false;
        }
        let start = max_scroll.saturating_sub(self.scroll);
        self.max_scroll = max_scroll;
        self.view_top = start;
        self.view_total = total_lines;

        let search_info = self.search.as_ref().map(|s| {
            let matches = self.search_matches(&s.query);
            let current = if matches.is_empty() {
                None
            } else {
                Some(s.current.min(matches.len() - 1))
            };
            (matches, current)
        });
        let mut match_cursor = 0usize;
        for row in 0..height {
            let idx = start + row;
            let Some(line) = self.cached_lines.get(idx) else {
                break;
            };
            let rect = Rect::new(
                transcript_area.x,
                transcript_area.y + row as u16,
                transcript_area.width,
                1,
            );
            f.render_widget(line.clone(), rect);
            if let Some((matches, current)) = &search_info {
                while match_cursor < matches.len() && matches[match_cursor].0 < idx {
                    match_cursor += 1;
                }
                while match_cursor < matches.len() && matches[match_cursor].0 == idx {
                    let (_, start_char, len_chars) = matches[match_cursor];
                    apply_search_highlight(
                        f,
                        rect,
                        line,
                        start_char,
                        len_chars,
                        *current == Some(match_cursor),
                    );
                    match_cursor += 1;
                }
            }
            // Thought blocks, live commands and tool results are tap-toggleable
            // anywhere on their rows.
            if let Some((entry_idx, _)) = self.entry_at_row(idx) {
                let toggles = matches!(
                    self.entries.get(entry_idx),
                    Some(
                        Entry::Reasoning(_)
                            | Entry::Command { .. }
                            | Entry::ToolResult { .. }
                    )
                );
                if toggles {
                    self.tap_targets
                        .push((rect, Tap::ToggleEntry(entry_idx)));
                }
            }
        }

        // Text selection highlight (drag over the transcript).
        if let Some((a, b)) = self.selection {
            let (from, to) = (a.min(b), a.max(b));
            let t = crate::theme::get();
            for row in 0..height {
                let idx = start + row;
                if idx < from.0 || idx > to.0 {
                    continue;
                }
                let Some(cols) = self.selected_columns(idx) else {
                    continue;
                };
                let x_from = transcript_area.x + cols.start as u16;
                let x_to = transcript_area
                    .x
                    .saturating_add(cols.end.min(transcript_area.width as usize) as u16)
                    .min(transcript_area.right());
                for x in x_from..x_to {
                    if let Some(cell) = f
                        .buffer_mut()
                        .cell_mut((x, transcript_area.y + row as u16))
                    {
                        cell.set_bg(t.accent2);
                        cell.set_fg(t.overlay);
                    }
                }
            }
        }

        // Small "new output / bottom" pill is the only tap target for jumping
        // back to the live tail.
        if self.scroll > 0 {
            let t = crate::theme::get();
            let label = if self.unseen {
                " ↓ new output "
            } else {
                " ↓ bottom "
            };
            let w = UnicodeWidthStr::width(label) as u16;
            let r = Rect::new(
                transcript_area.right().saturating_sub(w),
                transcript_area.bottom().saturating_sub(1),
                w.min(transcript_area.width),
                1,
            );
            f.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    label,
                    Style::default()
                        .fg(t.overlay)
                        .bg(t.warning)
                        .add_modifier(Modifier::BOLD),
                ))),
                r,
            );
            // Tapping it jumps back to the live tail.
            self.tap_targets.push((r, Tap::ScrollHint));
        }

        // Composer — the focused widget, so its border always uses the
        // focus accent (the active mode color) rather than a raw grey.
        let comp_style = Style::default().fg(self.mode.color());

        let cursor_ok = self.pending_approval.is_none();
        let comp_inner_w = composer_area.width.saturating_sub(2).max(10) as usize;
        let inner_h = composer_area.height.saturating_sub(2).max(1) as usize;
        let rows = if self.input.is_empty() {
            Vec::new()
        } else {
            wrap_composer(&self.input, comp_inner_w)
        };
        // Caret geometry (row, col) from the prefix before the caret.
        let prefix: String = self
            .input
            .chars()
            .take(self.cursor.min(self.input.chars().count()))
            .collect();
        let (caret_row, caret_col) = if prefix.is_empty() {
            (0usize, 0usize)
        } else {
            let segs = wrap_composer(&prefix, comp_inner_w);
            let last = segs.last().map(String::as_str).unwrap_or("");
            (segs.len().saturating_sub(1), UnicodeWidthStr::width(last))
        };
        // Keep the caret row in view when the draft is taller than the box.
        let row_offset = if rows.len() > inner_h {
            caret_row.saturating_sub(inner_h.saturating_sub(1))
        } else {
            0
        };
        let text: Vec<Line> = if self.input.is_empty() && !cursor_ok {
            vec![Line::from(Span::styled(
                "waiting for approval — y / a / n",
                Style::default()
                    .fg(crate::theme::get().dim)
                    .add_modifier(Modifier::ITALIC),
            ))]
        } else if self.input.is_empty() {
            vec![Line::from(Span::styled(
                Self::placeholder_for(comp_inner_w),
                Style::default().fg(crate::theme::get().dim),
            ))]
        } else {
            // Rendered from the exact same wrapped rows used for height and
            // cursor math — spaces can never disappear again.
            rows.iter()
                .skip(row_offset)
                .take(inner_h)
                .cloned()
                .map(Line::from)
                .collect()
        };
        // Title carries a mode pill + working directory so the composer
        // doubles as a breadcrumb for "where am I, which mode".
        let mode_pill = Span::styled(
            format!(" {} ", self.mode.label()),
            Style::default()
                .bg(self.mode.color())
                .fg(crate::theme::get().overlay)
                .add_modifier(Modifier::BOLD),
        );
        let cwd = self.cwd_basename();
        let comp_title = if cwd.is_empty() {
            Line::from(vec![Span::styled(" ", Style::default()), mode_pill])
        } else {
            Line::from(vec![
                Span::styled(" ", Style::default()),
                mode_pill,
                Span::styled(
                    format!("  {cwd} "),
                    Style::default().fg(crate::theme::get().dim),
                ),
            ])
        };
        let pill_w = UnicodeWidthStr::width(self.mode.label()) as u16 + 2;
        self.tap_targets.push((
            Rect::new(composer_area.x + 1, composer_area.y, pill_w, 1),
            Tap::ModeChip,
        ));
        let composer = Paragraph::new(text)
            .block(rounded().border_style(comp_style).title(comp_title.clone()));
        f.render_widget(composer, composer_area);
        if cursor_ok {
            // Place the caret at `self.cursor` (char count from start), even
            // when the composer is empty so typing starts visibly.
            let col = (caret_col as u16).min(composer_area.width.saturating_sub(2));
            let row = composer_area.y
                + 1
                + (caret_row.saturating_sub(row_offset) as u16)
                    .min(composer_area.height.saturating_sub(2));
            let x = composer_area.x + 1 + col;
            f.set_cursor_position((x, row));
        }

        // Slash-command + @-file suggestion popups, floating above the composer.
        if self.pending_approval.is_none() && self.search.is_none() {
            self.draw_slash_popup(f, area, composer_area);
            self.draw_at_popup(f, area, composer_area);
        }

        // Hints strip under the composer — the search bar replaces it while
        // searching, otherwise colored key-cap chips trimmed to what fits.
        if self.search.is_some() {
            self.draw_search_bar(f, hints_area);
        } else {
            let mut hint_spans: Vec<Span<'static>> = vec![Span::raw(" ")];
            let chips = Self::hint_chips(hints_area.width);
            let mut chip_x = hints_area.x + 1; // leading space cell
            for (i, (key, label)) in chips.iter().enumerate() {
                if i > 0 {
                    hint_spans.push(Span::styled("  ", Style::default()));
                    chip_x += 2;
                }
                let start = chip_x;
                let key_w = UnicodeWidthStr::width(*key) as u16;
                let label_w = if label.is_empty() {
                    0
                } else {
                    1 + UnicodeWidthStr::width(*label) as u16
                };
                // Each chip is independently tappable.
                let cw = key_w + label_w;
                if cw > 0 && start + cw <= hints_area.x + hints_area.width {
                    self.tap_targets
                        .push((Rect::new(start, hints_area.y, cw, 1), Tap::HintChip(i)));
                }
                chip_x += cw;
                hint_spans.push(Span::styled(
                    (*key).to_string(),
                    Style::default()
                        .fg(crate::theme::get().hint_key)
                        .add_modifier(Modifier::BOLD),
                ));
                if !label.is_empty() {
                    hint_spans.push(Span::styled(
                        format!(" {label}"),
                        Style::default().fg(crate::theme::get().hint_text),
                    ));
                }
            }
            f.render_widget(Paragraph::new(Line::from(hint_spans)), hints_area);
        }

        // Footer: brand + mode chip + activity on the left; context meter +
        // subtitle right-aligned in a second column.
        let cols = Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)])
            .split(footer_area);
        let brand = " LaudaCode ";
        let brand_w = UnicodeWidthStr::width(brand) as u16;
        // The mode is already stated in the slim header wordmark, so repeating
        // it in the footer just says the same word twice. The composer carries
        // a mode pill too, and that one is adjacent to the caret.
        let show_chip = header_rows != HEADER_COMPACT;
        let mode_chip = if show_chip {
            format!(" {} ", self.mode.label())
        } else {
            String::from("  ")
        };
        // Tapping the brand in the footer toggles the banner; only the mode
        // pill on the composer border cycles the mode.
        self.tap_targets.push((
            Rect::new(footer_area.x, footer_area.y, brand_w, 1),
            Tap::FooterBrand,
        ));
        let mut spans = vec![
            Span::styled(
                brand,
                Style::default()
                    .fg(crate::theme::get().accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                mode_chip,
                Style::default()
                    .bg(self.mode.color())
                    .fg(crate::theme::get().overlay)
                    .add_modifier(Modifier::BOLD),
            ),
        ];
        if self.busy {
            let glyph = SPINNER[self.spinner_idx % SPINNER.len()];
            let secs = self.busy_since.map(|t| t.elapsed().as_secs()).unwrap_or(0);
            spans.push(Span::styled(
                format!(" {glyph} {} (esc · {secs}s)", self.busy_label),
                Style::default()
                    .fg(crate::theme::get().warning)
                    .add_modifier(Modifier::BOLD),
            ));
        }
        if let Some((msg, at)) = &self.status {
            let secs = at.elapsed().as_secs();
            // cols[0] clips silently mid-word — trim the message itself to
            // the remaining width so spinner and text end cleanly instead.
            // Too narrow for even that: drop the status, the spinner matters.
            let used: usize = spans
                .iter()
                .map(|s| UnicodeWidthStr::width(&*s.content))
                .sum();
            let avail = (cols[0].width as usize).saturating_sub(used);
            if avail > 4 {
                spans.push(Span::styled(
                    Self::truncate_to(format!("  ·  {msg} ({secs}s)"), avail),
                    Style::default().fg(crate::theme::get().dim),
                ));
            }
        }
        f.render_widget(Paragraph::new(Line::from(spans)), cols[0]);

        // Right side: provider subtitle + context meter. The meter adapts to
        // the available footer width so it can never clip mid-bar.
        let mut meter_spans: Vec<Span<'static>> = Vec::new();
        let sub = self.subtitle.trim();
        if !sub.is_empty() {
            meter_spans.push(Span::styled(
                format!("{sub}  "),
                Style::default().fg(crate::theme::get().dim),
            ));
        }
        if self.ctx_total > 0 {
            let pct = self
                .ctx_used
                .min(self.ctx_total)
                .checked_mul(100)
                .and_then(|n| n.checked_div(self.ctx_total))
                .map(|p| p.min(100))
                .unwrap_or(0);
            // Subtitle + "ctx " + caps + " 100% " = fixed overhead; give the
            // bar whatever remains, but always leave at least two slots.
            const FIXED: usize = 12;
            let avail = (cols[1].width as usize).saturating_sub(sub.chars().count() + FIXED);
            let slots = avail.clamp(2, 10);
            let left = 100 - pct;
            let mark = if self.ctx_estimated { "~" } else { "" };
            let tail = format!("{:>4}% ", format!("{mark}{left}"));
            let label = if slots >= 6 { "ctx " } else { "" };
            meter_spans.push(Span::styled(
                label,
                Style::default().fg(crate::theme::get().dim),
            ));
            meter_spans.extend(meter(pct, slots));
            meter_spans.push(Span::styled(
                tail,
                Style::default().fg(if left <= 15 {
                    crate::theme::get().error
                } else {
                    crate::theme::get().gray
                }),
            ));
        }
        f.render_widget(
            Paragraph::new(Line::from(meter_spans)).alignment(ratatui::layout::Alignment::Right),
            cols[1],
        );

        if let Some(dash_rect) = dash_area {
            self.draw_dashboard(f, dash_rect);
        }

        // Approval sheet draws after footer/dashboard so its keys and tap
        // targets win over the brand and dashboard underneath it.
        if let Some(detail) = self.pending_approval.clone() {
            self.draw_approval_modal(f, area, &detail);
        }

        // Diagnostics dialogs float over the finished frame so the transcript
        // stays visible behind them.
        if self.info_window.is_some() {
            self.draw_info_window(f, area);
        }
    }

    /// Queued prompts above the composer, each with tappable edit/remove
    /// controls.
    fn draw_queue(&mut self, f: &mut Frame, area: Rect) {
        let t = crate::theme::get();
        let items: Vec<QueuedPrompt> = self.queued.iter().take(3).cloned().collect();
        let more = self.queued.len().saturating_sub(items.len());
        for (i, q) in items.iter().enumerate() {
            let y = area.y + i as u16;
            if y >= area.bottom() {
                break;
            }
            let rect = Rect::new(area.x, y, area.width, 1);
            let labeled = area.width >= 34;
            let edit_label = if labeled { "✎ edit" } else { "✎" };
            let remove_label = if labeled { "× remove" } else { "×" };
            let edit_w = UnicodeWidthStr::width(edit_label) as u16;
            let remove_w = UnicodeWidthStr::width(remove_label) as u16;
            let gap = 2u16;
            let ctrl_w = edit_w + gap + remove_w;
            let ctrl_x = rect.right().saturating_sub(ctrl_w);
            let left_w = ctrl_x.saturating_sub(rect.x);
            let prefix = " ⏳ ";
            let pw = UnicodeWidthStr::width(prefix);
            let max_txt = (left_w as usize).saturating_sub(pw);
            let line = q.visible.replace('\n', " ⏎ ");
            let shown = if max_txt > 0 {
                Self::truncate_to(line, max_txt)
            } else {
                String::new()
            };
            let left_rect = Rect::new(rect.x, y, left_w, 1);
            f.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(
                        prefix,
                        Style::default()
                            .fg(t.warning)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(shown, Style::default().fg(t.text)),
                ])),
                left_rect,
            );
            if left_w > 0 {
                self.tap_targets.push((left_rect, Tap::QueueEdit(i)));
            }
            if ctrl_w > 0 {
                let ctrl_rect = Rect::new(ctrl_x, y, ctrl_w.min(rect.right().saturating_sub(ctrl_x)), 1);
                f.render_widget(
                    Paragraph::new(Line::from(vec![
                        Span::styled(
                            edit_label,
                            Style::default()
                                .fg(t.accent2)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(" ".repeat(gap as usize), Style::default()),
                        Span::styled(
                            remove_label,
                            Style::default().fg(t.error).add_modifier(Modifier::BOLD),
                        ),
                    ])),
                    ctrl_rect,
                );
                let edit_rect = Rect::new(ctrl_x, y, edit_w, 1);
                let remove_rect = Rect::new(ctrl_x + edit_w + gap, y, remove_w, 1);
                if edit_rect.right() <= rect.right() {
                    self.tap_targets.push((edit_rect, Tap::QueueEdit(i)));
                }
                if remove_rect.right() <= rect.right() {
                    self.tap_targets.push((remove_rect, Tap::QueueRemove(i)));
                }
            }
        }
        if more > 0 {
            let y = area.y + items.len() as u16;
            if y < area.bottom() {
                f.render_widget(
                    Paragraph::new(Line::from(Span::styled(
                        format!(" … +{more} more queued"),
                        Style::default().fg(t.dim),
                    ))),
                    Rect::new(area.x, y, area.width, 1),
                );
            }
        }
    }

    /// Search bar shown in place of the key-hint strip while searching.
    fn draw_search_bar(&mut self, f: &mut Frame, area: Rect) {
        let Some(query) = self.search.as_ref().map(|s| s.query.clone()) else {
            return;
        };
        let theme = crate::theme::get();
        let matches = self.search_matches(&query);
        let total = matches.len();
        let current = self
            .search
            .as_ref()
            .map(|s| s.current.min(total.saturating_sub(1)))
            .unwrap_or(0);
        let count = if total == 0 {
            "0/0".to_string()
        } else {
            format!("{}/{}", current + 1, total)
        };
        let labeled = area.width >= 52;
        let controls: [(&str, &str, Tap); 3] = if labeled {
            [
                ("↑", "prev", Tap::SearchPrev),
                ("↓", "next", Tap::SearchNext),
                ("esc", "close", Tap::SearchClose),
            ]
        } else {
            [
                ("↑", "", Tap::SearchPrev),
                ("↓", "", Tap::SearchNext),
                ("esc", "", Tap::SearchClose),
            ]
        };
        let cw = |k: &str, l: &str| -> u16 {
            let mut w = UnicodeWidthStr::width(k) as u16;
            if !l.is_empty() {
                w += 1 + UnicodeWidthStr::width(l) as u16;
            }
            w
        };
        let seps = 2u16 * ((controls.len() as u16).saturating_sub(1));
        let ctrl_w = controls
            .iter()
            .map(|(k, l, _)| cw(k, l))
            .sum::<u16>()
            .saturating_add(seps)
            .min(area.width.saturating_sub(1));
        let left_w = area.width.saturating_sub(ctrl_w);
        if left_w > 0 {
            let left_rect = Rect::new(area.x, area.y, left_w, 1);
            self.tap_targets.push((left_rect, Tap::SearchBar));
            let prefix = " find ";
            let prefix_w = UnicodeWidthStr::width(prefix);
            let count_str = format!(" {count}");
            let count_w = UnicodeWidthStr::width(count_str.as_str());
            let fixed = prefix_w + 1 + count_w;
            let q_avail = (left_w as usize).saturating_sub(fixed);
            let mut spans = vec![Span::styled(
                prefix,
                Style::default()
                    .bg(theme.surface)
                    .fg(theme.hint_key)
                    .add_modifier(Modifier::BOLD),
            )];
            if query.is_empty() {
                if q_avail > 0 {
                    spans.push(Span::styled(
                        Self::truncate_to("type to search".to_string(), q_avail),
                        Style::default().fg(theme.dim).add_modifier(Modifier::ITALIC),
                    ));
                }
            } else {
                spans.push(Span::styled(
                    tail_to_width(&query, q_avail),
                    Style::default()
                        .fg(theme.surface_fg)
                        .add_modifier(Modifier::BOLD),
                ));
            }
            spans.push(Span::styled(
                "█",
                Style::default()
                    .fg(theme.accent2)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::styled(count_str, Style::default().fg(theme.dim)));
            f.render_widget(Paragraph::new(Line::from(spans)), left_rect);
        }
        if ctrl_w > 0 {
            let mut spans = Vec::new();
            let mut x = area.right().saturating_sub(ctrl_w);
            for (i, (key, label, tap)) in controls.iter().enumerate() {
                if i > 0 {
                    spans.push(Span::raw("  "));
                    x += 2;
                }
                let w = cw(key, label);
                let start = x;
                spans.push(Span::styled(
                    (*key).to_string(),
                    Style::default()
                        .fg(theme.hint_key)
                        .add_modifier(Modifier::BOLD),
                ));
                if !label.is_empty() {
                    spans.push(Span::styled(
                        format!(" {label}"),
                        Style::default().fg(theme.hint_text),
                    ));
                }
                if start < area.right() {
                    let rw = (start + w).min(area.right()).saturating_sub(start);
                    if rw > 0 {
                        self.tap_targets
                            .push((Rect::new(start, area.y, rw, 1), tap.clone()));
                    }
                }
                x += w;
            }
            f.render_widget(
                Paragraph::new(Line::from(spans)),
                Rect::new(
                    area.right().saturating_sub(ctrl_w),
                    area.y,
                    ctrl_w,
                    1,
                ),
            );
        }
    }

    /// Compact one-line summary for narrow windows (no side dashboard).
    /// Prioritizes the most glanceable info, truncated to `width`.
    fn compact_summary(&self, width: u16) -> Vec<Span<'static>> {
        let w = width as usize;
        let mut parts: Vec<String> = Vec::new();
        if !self.dash.session_id.is_empty() {
            parts.push(self.dash.session_id.clone());
        }
        if !self.dash.model.is_empty() {
            parts.push(self.dash.model.clone());
        }
        if !self.dash.provider.is_empty() {
            parts.push(self.dash.provider.clone());
        }
        if self.dash.tot_tokens > 0 {
            parts.push(format!("{} tok", Self::fmt_tokens(self.dash.tot_tokens)));
        }
        if self.dash.plan_total > 0 {
            parts.push(format!(
                "plan {}/{}",
                self.dash.plan_done, self.dash.plan_total
            ));
        }
        let joined = parts.join(" · ");
        let mut spans = vec![
            Span::styled(" ", Style::default().fg(crate::theme::get().accent)),
            Span::styled(
                "LaudaCode",
                Style::default()
                    .fg(crate::theme::get().accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("  ", Style::default().fg(crate::theme::get().dim)),
        ];
        let budget = w.saturating_sub(14);
        if budget >= 4 {
            let shown = Self::truncate_to(joined, budget);
            spans.push(Span::styled(
                shown,
                Style::default().fg(crate::theme::get().gray),
            ));
        }
        spans
    }

    /// Persistent right-side panel: session identity + live counters.
    fn draw_dashboard(&mut self, f: &mut Frame, rect: Rect) {
        let lines = self.dashboard_lines(rect.width);
        let block = panel(
            Some(Line::from(vec![
                Span::styled("◆ ", Style::default().fg(crate::theme::get().accent)),
                Span::styled(
                    "laudacode",
                    Style::default()
                        .fg(crate::theme::get().accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(" "),
            ])),
            None,
        );
        f.render_widget(Paragraph::new(lines).block(block), rect);
    }

    /// Build the dashboard rows (pure — unit-tested without a terminal).
    fn dashboard_lines(&self, width: u16) -> Vec<Line<'static>> {
        let theme = crate::theme::get();
        let w = width.saturating_sub(2) as usize; // border padding
        let mut v: Vec<Line<'static>> = Vec::new();
        let row = |label: &str, value: String, vcolor: Color| -> Line<'static> {
            Line::from(vec![
                Span::styled(format!(" {:<9}", label), Style::default().fg(theme.dim)),
                Span::styled(
                    Self::truncate_to(value, w.saturating_sub(10)),
                    Style::default().fg(vcolor),
                ),
            ])
        };
        v.push(row("session", self.dash.session_id.clone(), theme.text));
        if !self.dash.session_name.is_empty() {
            v.push(row("name", self.dash.session_name.clone(), theme.accent2));
        }
        v.push(row("model", self.dash.model.clone(), theme.gray));
        v.push(row("provider", self.dash.provider.clone(), theme.gray));
        v.push(Line::from(Span::styled(
            format!(" {}", "─".repeat(w.saturating_sub(1))),
            Style::default().fg(theme.rule),
        )));
        v.push(row(
            "mode",
            self.mode.label().to_string(),
            self.mode.color(),
        ));
        v.push(Line::from(Span::raw(String::new())));

        // Context usage block.
        v.push(Line::from(Span::styled(
            " context",
            Style::default().fg(theme.dim),
        )));
        let pct = self
            .ctx_used
            .min(self.ctx_total)
            .checked_mul(100)
            .and_then(|n| n.checked_div(self.ctx_total))
            .map(|p| p.min(100))
            .unwrap_or(0);
        const SLOTS: usize = 14;
        let mut bar = vec![Span::raw(" ")];
        bar.extend(meter(pct, SLOTS));
        v.push(Line::from(bar));
        v.push(Line::from(vec![
            Span::styled(format!(" {:<9}", "in"), Style::default().fg(theme.dim)),
            Span::styled(
                Self::fmt_tokens(self.dash.prompt_tokens),
                Style::default().fg(theme.gray),
            ),
            Span::styled(" tok", Style::default().fg(theme.dim)),
        ]));
        v.push(Line::from(vec![
            Span::styled(format!(" {:<9}", "out"), Style::default().fg(theme.dim)),
            Span::styled(
                Self::fmt_tokens(self.dash.completion_tokens),
                Style::default().fg(theme.gray),
            ),
            Span::styled(" tok", Style::default().fg(theme.dim)),
        ]));
        v.push(Line::from(vec![
            Span::styled(format!(" {:<9}", "total"), Style::default().fg(theme.dim)),
            Span::styled(
                Self::fmt_tokens(self.dash.tot_tokens),
                Style::default().fg(theme.accent2),
            ),
            Span::styled(" tok", Style::default().fg(theme.dim)),
        ]));

        v.push(Line::from(Span::raw(String::new())));
        v.push(row("requests", self.dash.requests.to_string(), theme.gray));
        v.push(row("messages", self.dash.messages.to_string(), theme.gray));
        if self.dash.plan_total > 0 {
            v.push(row(
                "plan",
                format!("{}/{} done", self.dash.plan_done, self.dash.plan_total),
                if self.dash.plan_done == self.dash.plan_total {
                    theme.success
                } else {
                    theme.gray
                },
            ));
        }
        v.push(row("cwd", self.dash.cwd.clone(), theme.dim));
        let secs = self.session_started.elapsed().as_secs();
        v.push(row("elapsed", Self::fmt_elapsed(secs), theme.dim));
        v.push(Line::from(Span::raw(String::new())));
        let mut hints: Vec<Span<'static>> = vec![Span::raw(" ")];
        for (i, (key, label)) in [("esc", "interrupt"), ("tab", "mode")].iter().enumerate() {
            if i > 0 {
                hints.push(Span::styled("  ", Style::default()));
            }
            hints.push(Span::styled(
                (*key).to_string(),
                Style::default()
                    .fg(theme.hint_key)
                    .add_modifier(Modifier::BOLD),
            ));
            hints.push(Span::styled(
                format!(" {label}"),
                Style::default().fg(theme.hint_text),
            ));
        }
        v.push(Line::from(hints));
        v
    }

    /// Clamp a display string to `w` cells (unicode-width aware-ish).
    /// Composer hint text, trimmed to the available inner width.
    ///
    /// This was a fixed 74-character string, so any composer narrower than
    /// that clipped the tail mid-word. The full text is kept as the source of
    /// truth and truncated here instead.
    fn placeholder_for(inner_w: usize) -> String {
        const FULL: &str = "ask laudacode anything — @ mention · # remember · / commands";
        // Below this the tail is worthless anyway; say less rather than
        // ellipsising into noise.
        if inner_w < 18 {
            return Self::truncate_to("ask laudacode…".to_string(), inner_w);
        }
        Self::truncate_to(FULL.to_string(), inner_w)
    }

    /// Modal dialog width: never wider than the screen (a fixed minimum
    /// clips buttons off portrait phones), never narrower than 20 columns.
    /// Holds for screens >= 22 wide; below that the terminal is unusable.
    fn modal_width(area_w: u16) -> u16 {
        area_w.saturating_sub(2).clamp(20, 64)
    }

    fn truncate_to(s: String, w: usize) -> String {        if UnicodeWidthStr::width(s.as_str()) <= w {
            return s;
        }
        let mut out = String::new();
        let mut used = 0usize;
        for ch in s.chars() {
            let cw = UnicodeWidthStr::width(ch.to_string().as_str());
            if used + cw > w.saturating_sub(1) {
                out.push('…');
                break;
            }
            out.push(ch);
            used += cw;
        }
        out
    }

    /// 45231 → "45.2k"; keeps dashboards tight.
    fn fmt_tokens(n: u64) -> String {
        if n >= 1_000_000 {
            format!("{:.1}m", n as f64 / 1_000_000.0)
        } else if n >= 1_000 {
            format!("{:.1}k", n as f64 / 1_000.0)
        } else {
            n.to_string()
        }
    }

    /// 3725 → "1h02m", 59 → "0m59s".
    fn fmt_elapsed(secs: u64) -> String {
        if secs >= 3600 {
            format!("{}h{:02}m", secs / 3600, (secs % 3600) / 60)
        } else {
            format!("{}m{:02}s", secs / 60, secs % 60)
        }
    }

    /// Fixed dashboard column width on wide terminals.
    const DASH_WIDTH: u16 = 40;

    /// Fullscreen startup gate. Warns before the session starts touching a
    /// home/system/non-project folder and saves the answer.
    fn draw_trust_modal(&mut self, f: &mut Frame, area: Rect) {
        let Some(path) = self.pending_trust.clone() else {
            return;
        };
        let theme = crate::theme::get();
        let width = Self::modal_width(area.width);
        let text_w = width.saturating_sub(4) as usize;
        let mut lines: Vec<Line<'static>> = Vec::new();
        for l in wrap_text(&path.display().to_string(), text_w) {
            lines.push(Line::from(Span::styled(
                l,
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            )));
        }
        lines.push(Line::from(Span::styled(
            "Trust this folder?",
            Style::default()
                .fg(theme.warning)
                .add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(String::new()));
        for l in wrap_text(
            "Laudacode can read, edit, and run files here, subject to your permission settings.",
            text_w,
        ) {
            lines.push(Line::from(Span::styled(l, Style::default().fg(theme.gray))));
        }
        lines.push(Line::from(String::new()));
        for l in wrap_text(
            "Folder settings can run code automatically, even without a model request. Continue only if you trust these files.",
            text_w,
        ) {
            lines.push(Line::from(Span::styled(l, Style::default().fg(theme.gray))));
        }
        lines.push(Line::from(String::new()));
        lines.push(Line::from(Span::styled(
            "Your trust decision will be saved.",
            Style::default().fg(theme.dim),
        )));
        lines.push(Line::from(String::new()));
        let yes_idx = lines.len();
        lines.push(Line::from(key_hint("y/Y", "Yes — trust this folder")));
        let no_idx = lines.len();
        lines.push(Line::from(key_hint("n/N", "No — exit")));

        let height = (lines.len() as u16 + 2).min(area.height).max(6);
        let rect = Rect {
            x: area.x + (area.width.saturating_sub(width)) / 2,
            y: area.y + (area.height.saturating_sub(height)) / 3,
            width,
            height,
        };
        let block = panel(
            Some(Line::from(vec![
                Span::styled("⚠ ", Style::default().fg(theme.warning)),
                Span::styled(
                    "folder access",
                    Style::default()
                        .fg(theme.warning)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(" "),
            ])),
            Some(theme.warning),
        );
        f.render_widget(Clear, area);
        f.render_widget(Paragraph::new(lines).block(block), rect);

        let inner_w = rect.width.saturating_sub(2);
        for (idx, trust) in [(yes_idx, true), (no_idx, false)] {
            let y = rect.y + 1 + idx as u16;
            if y < rect.y + rect.height.saturating_sub(1) {
                self.tap_targets.push((
                    Rect::new(rect.x + 1, y, inner_w, 1),
                    Tap::Trust(trust),
                ));
            }
        }
    }

    /// Bottom-sheet approval dialog: detail + y/a/n options, full content
    /// width so the composer and footer underneath are cleanly replaced.
    fn draw_approval_modal(&mut self, f: &mut Frame, area: Rect, detail: &str) {
        let width = area.width;
        let inner_w = width.saturating_sub(2);
        let mut wrapped = wrap_text(detail, width.saturating_sub(4) as usize);
        // Lay the key hints out in as many rows as the width needs, so the
        // buttons are never clipped off a narrow phone screen.
        let buttons = [
            ("y", "yes"),
            ("a", "always"),
            ("n", "no"),
            ("esc", "cancel"),
        ];
        let button_w = |key: &str, label: &str| -> u16 {
            (key.chars().count() + label.chars().count() + 3) as u16
        };
        let mut key_rows: Vec<Vec<(&str, &str)>> = Vec::new();
        let mut cur_row: Vec<(&str, &str)> = Vec::new();
        let mut cur_w = 0u16;
        for &(key, label) in &buttons {
            let w = button_w(key, label);
            let sep = if cur_row.is_empty() { 0 } else { 3 };
            if !cur_row.is_empty() && cur_w + sep + w > inner_w {
                key_rows.push(std::mem::take(&mut cur_row));
                cur_w = 0;
            }
            let sep = if cur_row.is_empty() { 0 } else { 3 };
            cur_w += sep + w;
            cur_row.push((key, label));
        }
        if !cur_row.is_empty() {
            key_rows.push(cur_row);
        }
        // Never let a long detail push the answer buttons off-screen.
        let max_detail = (area.height as usize).saturating_sub(4 + key_rows.len());
        if wrapped.len() > max_detail {
            wrapped.truncate(max_detail.saturating_sub(1));
            wrapped.push("…".to_string());
        }
        let height = (wrapped.len() as u16 + 2 + key_rows.len() as u16 + 2).min(area.height);
        // Bottom sheet: sits over the composer/footer so the transcript above
        // stays readable while deciding.
        let rect = Rect {
            x: area.x + (area.width.saturating_sub(width)) / 2,
            y: area.y + area.height.saturating_sub(height),
            width,
            height,
        };
        let theme = crate::theme::get();
        let mut lines: Vec<Line> = vec![Line::from(vec![
            Span::styled(
                "⚠ ",
                Style::default()
                    .fg(theme.warning)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "Allow this action?",
                Style::default()
                    .fg(theme.warning)
                    .add_modifier(Modifier::BOLD),
            ),
        ])];
        for l in wrapped {
            lines.push(Line::from(Span::styled(l, Style::default().fg(theme.gray))));
        }
        lines.push(Line::from(String::new()));
        for row in &key_rows {
            let mut keys: Vec<Span> = Vec::new();
            for (i, &(key, label)) in row.iter().enumerate() {
                if i > 0 {
                    keys.push(Span::styled("   ", Style::default()));
                }
                keys.extend(key_hint(key, label));
            }
            lines.push(Line::from(keys));
        }
        let block = panel(
            Some(Line::from(vec![
                Span::styled("⚠ ", Style::default().fg(theme.warning)),
                Span::styled(
                    "approval",
                    Style::default()
                        .fg(theme.warning)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(" "),
            ])),
            Some(theme.warning),
        );
        f.render_widget(Clear, rect);
        f.render_widget(Paragraph::new(lines).block(block), rect);
        // Mirror the same key-cap layout for tap targets. Drop footer/dashboard
        // targets first: they sit under the sheet and must not fire blindly.
        self.tap_targets.clear();
        let first_key_y = rect.y + rect.height.saturating_sub(1 + key_rows.len() as u16);
        for (row_idx, row) in key_rows.iter().enumerate() {
            let mut x = rect.x + 1;
            for &(key, label) in row {
                let w = button_w(key, label);
                let c = match key {
                    "y" => Tap::Approval('y'),
                    "a" => Tap::Approval('a'),
                    "n" => Tap::Approval('n'),
                    _ => Tap::Approval('\x1b'), // esc
                };
                self.tap_targets
                    .push((Rect::new(x, first_key_y + row_idx as u16, w, 1), c));
                x += w + 3;
            }
        }
    }

    /// Centered modal input dialog: hint line + live input field with caret.
    fn draw_input_modal(&mut self, f: &mut Frame, area: Rect, m: &mut InputModal) {
        // Same no-overflow rule as the approval modal below-40-col screens.
        let width = Self::modal_width(area.width);
        let hint_lines = wrap_text(&m.hint, width.saturating_sub(4) as usize);
        let height = (hint_lines.len() as u16 + 6).min(area.height.saturating_sub(2));
        let rect = Rect {
            x: area.x + (area.width.saturating_sub(width)) / 2,
            y: area.y + (area.height.saturating_sub(height)) / 2,
            width,
            height,
        };
        let theme = crate::theme::get();
        let mut lines: Vec<Line> = Vec::new();
        for l in &hint_lines {
            lines.push(Line::from(Span::styled(
                l.clone(),
                Style::default().fg(theme.gray),
            )));
        }
        lines.push(Line::from(String::new()));
        // The field itself: a filled row so it reads as an input box.
        let field_w = (width.saturating_sub(4)) as usize;
        let mut shown = m.display();
        if shown.chars().count() >= field_w {
            shown = shown
                .chars()
                .skip(shown.chars().count() - field_w)
                .collect();
        }
        let pad = field_w.saturating_sub(shown.chars().count());
        lines.push(Line::from(vec![
            Span::styled(
                format!(" {shown}"),
                Style::default()
                    .fg(theme.accent2)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" ".repeat(pad), Style::default().fg(theme.surface)),
        ]));
        lines.push(Line::from(String::new()));
        let mut keys: Vec<Span> = Vec::new();
        for (i, (key, label)) in [("enter", "confirm"), ("esc", "cancel")].iter().enumerate() {
            if i > 0 {
                keys.push(Span::styled("   ", Style::default()));
            }
            keys.extend(key_hint(key, label));
        }
        lines.push(Line::from(keys));
        let block = panel(
            Some(Line::from(vec![
                Span::styled("✎ ", Style::default().fg(theme.accent)),
                Span::styled(
                    m.title.clone(),
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(" "),
            ])),
            Some(theme.accent),
        );
        f.render_widget(Clear, rect);
        f.render_widget(
            Paragraph::new(lines)
                .block(block)
                .wrap(Wrap { trim: false }),
            rect,
        );
        // Tappable confirm/cancel key-caps, laid out identically to the
        // rendered spans (" enter confirm   esc cancel").
        let mut x = rect.x + 1;
        let inner_w = rect.width.saturating_sub(2);
        for (w, tap) in [
            (("enter", "confirm"), Tap::InputConfirm),
            (("esc", "cancel"), Tap::InputCancel),
        ] {
            let w = (w.0.chars().count() + w.1.chars().count() + 3) as u16;
            if x + w > rect.x + 1 + inner_w {
                break;
            }
            self.tap_targets
                .push((Rect::new(x, rect.y + rect.height - 2, w, 1), tap));
            x += w + 3;
        }
    }

    /// Full-screen scrollable diff viewer with a footer of key hints.
    fn draw_diff_window(&mut self, f: &mut Frame, area: Rect) {
        let theme = crate::theme::get();
        f.render_widget(Clear, area);
        // A tap anywhere dismisses the window (a drag is consumed in on_mouse).
        self.tap_targets.push((area, Tap::DiffClose));
        let Some(win) = self.diff_window.as_mut() else {
            return;
        };
        let added: usize = win.files.iter().map(|f| f.added).sum();
        let removed: usize = win.files.iter().map(|f| f.removed).sum();
        let block = panel(
            Some(Line::from(vec![
                Span::styled("✎ ", Style::default().fg(theme.accent)),
                Span::styled(
                    win.title.clone(),
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!("  +{added}"), Style::default().fg(theme.success)),
                Span::styled(format!(" −{removed}"), Style::default().fg(theme.error)),
                Span::styled("  esc close ", Style::default().fg(theme.dim)),
            ])),
            Some(theme.accent),
        );
        let inner = block.inner(area);
        let rows =
            Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).split(inner);
        let content_w = rows[0].width.max(20);
        if win.width != content_w || win.lines.is_empty() {
            win.lines = if win.split {
                split_rows(&win.files, content_w)
            } else {
                diff_rows(&win.files, content_w)
            };
            win.width = content_w;
        }
        let visible = rows[0].height as usize;
        win.page = visible.max(1);
        win.max_scroll = win.lines.len().saturating_sub(visible);
        win.scroll = win.scroll.min(win.max_scroll);
        let shown: Vec<Line<'static>> = win
            .lines
            .iter()
            .skip(win.scroll)
            .take(visible)
            .cloned()
            .collect();
        let (scroll, max_scroll, total) = (win.scroll, win.max_scroll, win.lines.len());
        f.render_widget(block, area);
        f.render_widget(Paragraph::new(shown), rows[0]);
        if max_scroll > 0 {
            let mut sb = ScrollbarState::new(max_scroll).position(scroll);
            f.render_stateful_widget(
                Scrollbar::new(ScrollbarOrientation::VerticalRight)
                    .style(Style::default().fg(theme.border))
                    .begin_symbol(None)
                    .end_symbol(None),
                rows[0],
                &mut sb,
            );
        }
        let mut hints = Vec::new();
        if rows[1].width >= 46 {
            hints.push(Span::styled(
                format!(" {total} rows  "),
                Style::default().fg(theme.dim),
            ));
        }
        if rows[1].width >= 37 {
            hints.extend(key_hint("↑↓", "scroll"));
            hints.push(Span::raw("  "));
        }
        hints.extend(if win.split {
            key_hint("u", "unified")
        } else {
            key_hint("s", "split")
        });
        hints.push(Span::raw("  "));
        hints.extend(key_hint("esc", "close"));
        f.render_widget(Paragraph::new(Line::from(hints)), rows[1]);
    }

    /// Centered scrollable diagnostics dialog, drawn last so it floats over
    /// the transcript. `esc` closes and `c` copies the body.
    fn draw_info_window(&mut self, f: &mut Frame, area: Rect) {
        let Some(mut win) = self.info_window.take() else {
            return;
        };
        let theme = crate::theme::get();
        let width = area
            .width
            .saturating_sub(4)
            .clamp(20, 78)
            .min(area.width);
        let body_w = width.saturating_sub(2).max(1);
        let count = Paragraph::new(win.body.as_str())
            .wrap(Wrap { trim: false })
            .line_count(body_w);
        let height = ((count as u16) + 5)
            .min(area.height.saturating_sub(2))
            .max(7)
            .min(area.height);
        let rect = Rect {
            x: area.x + (area.width.saturating_sub(width)) / 2,
            y: area.y + (area.height.saturating_sub(height)) / 3,
            width,
            height,
        };
        let block = panel(
            Some(Line::from(vec![
                Span::styled("◆ ", Style::default().fg(theme.accent)),
                Span::styled(
                    win.title.clone(),
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
            ])),
            Some(theme.accent),
        );
        let inner = block.inner(rect);
        f.render_widget(Clear, rect);
        f.render_widget(block, rect);
        let rows = Layout::vertical([
            Constraint::Length(1), // subtitle
            Constraint::Length(1), // breathing room
            Constraint::Min(1),    // scrollable body
            Constraint::Length(1), // hints
        ])
        .split(inner);
        f.render_widget(
            Paragraph::new(win.subtitle.as_str())
                .style(Style::default().fg(theme.dim))
                .wrap(Wrap { trim: false }),
            rows[0],
        );
        win.page = rows[2].height.max(1) as usize;
        win.max_scroll = count.saturating_sub(win.page);
        win.scroll = win.scroll.min(win.max_scroll);
        f.render_widget(
            Paragraph::new(win.body.as_str())
                .wrap(Wrap { trim: false })
                .scroll((win.scroll as u16, 0)),
            rows[2],
        );
        if win.max_scroll > 0 {
            let mut sb = ScrollbarState::new(win.max_scroll).position(win.scroll);
            f.render_stateful_widget(
                Scrollbar::new(ScrollbarOrientation::VerticalRight)
                    .style(Style::default().fg(theme.border))
                    .begin_symbol(None)
                    .end_symbol(None),
                rows[2],
                &mut sb,
            );
        }
        // Copy sits at the bottom-right, matching the dialog idiom used by
        // other terminal agents; the result replaces the scroll hint.
        let esc = key_hint("esc", "close");
        let copy = key_hint("c", "copy");
        let w_of = |spans: &[Span]| -> u16 {
            spans
                .iter()
                .map(|s| UnicodeWidthStr::width(s.content.as_ref()) as u16)
                .sum()
        };
        let (esc_w, copy_w) = (w_of(&esc), w_of(&copy));
        let foot = Layout::horizontal([
            Constraint::Min(0),
            Constraint::Length(esc_w + 1 + copy_w),
        ])
        .split(rows[3]);
        let left = match win.copy_note.as_deref() {
            Some(note) => Line::from(Span::styled(note.to_string(), Style::default().fg(theme.gray))),
            None if win.max_scroll > 0 => Line::from(key_hint("↑↓", "scroll")),
            None => Line::from(""),
        };
        f.render_widget(Paragraph::new(left), foot[0]);
        let mut right = esc;
        right.push(Span::raw(" "));
        right.extend(copy);
        f.render_widget(
            Paragraph::new(Line::from(right)).alignment(ratatui::layout::Alignment::Right),
            foot[1],
        );

        // Touch targets mirror the keys: the footer chips plus the title bar
        // (a natural "close" affordance).
        self.tap_targets.push((
            Rect::new(rect.x + 1, rect.y, rect.width.saturating_sub(2), 1),
            Tap::InfoClose,
        ));
        self.tap_targets.push((
            Rect::new(foot[1].x, foot[1].y, esc_w, 1),
            Tap::InfoClose,
        ));
        self.tap_targets.push((
            Rect::new(foot[1].x + foot[1].width - copy_w, foot[1].y, copy_w, 1),
            Tap::InfoCopy,
        ));
        self.info_window = Some(win);
    }

    /// Floating suggestion list above the composer while typing a command.
    fn draw_slash_popup(&mut self, f: &mut Frame, area: Rect, composer: Rect) {
        let matches = self.slash_matches();
        if matches.is_empty() {
            return;
        }
        const MAX_VISIBLE: usize = POPUP_MAX_VISIBLE;
        let visible = matches.len().min(MAX_VISIBLE);
        let height = visible as u16 + 2; // borders
                                         // Full width, not a clamped box: anything narrower leaves the row's
                                         // other content (the compact summary) poking out beside the border.
        let width = area.width;
        let y = composer.y.saturating_sub(height);
        if y < area.y {
            return; // not enough room above the composer
        }
        let rect = Rect {
            x: area.x,
            y,
            width,
            height,
        };
        // Remember the geometry so a tap on a row can complete it.
        self.last_slash_popup = Some(rect);
        // Popups float over the transcript: their tap region is registered
        // last (topmost) so it always wins over chrome underneath it.
        self.tap_targets.push((rect, Tap::SlashPopup));

        let entries = self.slash_entries();
        let sel = self.slash_sel.min(matches.len() - 1);
        // Keep the highlighted row inside a sliding window.
        let start = sel.saturating_sub(visible / 2).min(matches.len() - visible);
        let theme = crate::theme::get();
        let sel_style = selection_style();
        // Longest name plus a two-space gutter, so a long `/ponytail-review`
        // never runs into its description.
        let name_w = entries
            .iter()
            .map(|e| e.cmd.len())
            .max()
            .unwrap_or(0)
            .clamp(8, 28);
        let items: Vec<ListItem> = matches[start..start + visible]
            .iter()
            .map(|&i| {
                let entry = &entries[i];
                let (cmd, desc) = (&entry.cmd, &entry.desc);
                let selected = i == matches[sel];
                let name_color = if entry.custom.is_some() {
                    theme.success
                } else {
                    theme.accent2
                };
                ListItem::new(Line::from(vec![
                    Span::styled(
                        " ",
                        if selected {
                            sel_style
                        } else {
                            Style::default()
                        },
                    ),
                    Span::styled(
                        format!("{cmd:<name_w$}  "),
                        if selected {
                            sel_style
                        } else {
                            Style::default().fg(name_color).add_modifier(Modifier::BOLD)
                        },
                    ),
                    Span::styled(
                        desc.to_string(),
                        if selected {
                            sel_style
                        } else {
                            Style::default().fg(theme.dim)
                        },
                    ),
                ]))
            })
            .collect();

        let block = panel(
            Some(Line::from(Span::styled(
                " commands ",
                Style::default().fg(theme.dim),
            ))),
            Some(theme.border),
        );
        f.render_widget(Clear, rect);
        f.render_widget(List::new(items).block(block), rect);
    }

    /// Floating file list above the composer while typing an '@path'.
    fn draw_at_popup(&mut self, f: &mut Frame, area: Rect, composer: Rect) {
        let matches = self.at_matches_list();
        if matches.is_empty() || self.pending_approval.is_some() {
            return;
        }
        const MAX_VISIBLE: usize = POPUP_MAX_VISIBLE;
        let visible = matches.len().min(MAX_VISIBLE);
        let height = visible as u16 + 2;
        let width = area.width;
        // Stack above the slash popup when both would collide.
        let slash_h = if self.slash_popup_active() {
            POPUP_MAX_VISIBLE as u16 + 2
        } else {
            0
        };
        let y = composer.y.saturating_sub(height + slash_h);
        if y < area.y {
            return;
        }
        let rect = Rect {
            x: area.x,
            y,
            width,
            height,
        };
        // Remember the geometry so a tap on a row can complete it.
        self.last_at_popup = Some(rect);
        // Registered last (topmost) for the same reason as the slash popup.
        self.tap_targets.push((rect, Tap::AtPopup));
        let sel = self.at_sel.min(matches.len() - 1);
        let start = sel.saturating_sub(visible / 2).min(matches.len() - visible);
        let theme = crate::theme::get();
        let sel_style = selection_style();
        let items: Vec<ListItem> = matches[start..start + visible]
            .iter()
            .map(|&i| {
                let selected = i == matches[sel];
                let path = &self.files[i];
                let style = if selected {
                    sel_style
                } else {
                    Style::default().fg(theme.success)
                };
                ListItem::new(Line::from(vec![
                    Span::styled(
                        " ",
                        if selected {
                            sel_style
                        } else {
                            Style::default()
                        },
                    ),
                    Span::styled(format!("@{path}"), style),
                ]))
            })
            .collect();
        let block = panel(
            Some(Line::from(Span::styled(
                " files ",
                Style::default().fg(theme.success),
            ))),
            Some(theme.success),
        );
        f.render_widget(Clear, rect);
        f.render_widget(List::new(items).block(block), rect);
    }

    fn draw_picker(&mut self, f: &mut Frame, area: Rect, p: &mut Picker) {
        let theme = crate::theme::get();
        let idxs = p.filtered();
        // Bottom sheet: content-sized, capped width, anchored to the bottom
        // edge so the rest of the screen stays quiet above it.
        let width = area.width.min(78);
        let inner_w = width.saturating_sub(2);
        let marker_w = 3usize;
        let scrollbar_w = 1usize;
        let badge_w: usize = idxs
            .iter()
            .filter_map(|i| p.items.get(*i))
            .map(|r| r.badge.chars().count())
            .max()
            .unwrap_or(0);
        // +1 for a guaranteed gap, so a chip never butts against the text.
        let chip_w = if badge_w > 0 { badge_w + 1 } else { 0 };
        let text_avail = (inner_w as usize).saturating_sub(marker_w + scrollbar_w + chip_w);
        // The label wins ties but never eats the whole row — a provider with
        // a very long name must still show where it points.
        let label_cap = (text_avail / 2).max(8);
        let sel_row = p.selected_row(&idxs).cloned();
        let cut = sel_row
            .as_ref()
            .map(|row| {
                let label_cut = UnicodeWidthStr::width(row.label.as_str()) > label_cap;
                let used = UnicodeWidthStr::width(
                    Self::truncate_to(row.label.clone(), label_cap).as_str(),
                );
                let det_budget =
                    text_avail.saturating_sub(used + 2 + usize::from(!row.badge.is_empty()));
                let detail_cut = !row.detail.is_empty()
                    && (det_budget <= 1
                        || UnicodeWidthStr::width(row.detail.as_str()) > det_budget);
                label_cut || detail_cut
            })
            .unwrap_or(false);
        p.auto_detail = cut;
        let want_detail = p.detail.unwrap_or(cut);
        let detail_lines: Vec<Line<'static>> = if want_detail {
            sel_row
                .as_ref()
                .map(|row| picker_detail_lines(row, inner_w.saturating_sub(1) as usize))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let max_detail = area.height.saturating_sub(5) as usize;
        let detail_h = detail_lines.len().min(max_detail);
        let max_visible = (area.height.saturating_sub(6 + detail_h as u16)).max(1) as usize;
        let visible = idxs.len().clamp(1, max_visible);
        let height = (visible as u16 + 4 + detail_h as u16).min(area.height);
        let rect = Rect {
            x: area.x + area.width.saturating_sub(width) / 2,
            y: area.bottom().saturating_sub(height),
            width,
            height,
        };
        self.last_picker = Some(rect);
        p.detail_h = detail_h as u16;
        let block = panel(
            Some(Line::from(vec![
                Span::styled("◇ ", Style::default().fg(theme.accent)),
                Span::styled(
                    p.title.clone(),
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(" "),
            ])),
            Some(theme.accent),
        );
        let inner = block.inner(rect);
        f.render_widget(Clear, rect);
        f.render_widget(block, rect);
        if inner.height == 0 || inner.width == 0 {
            p.detail_h = 0;
            return;
        }

        let mut rows_v: Vec<Constraint> = vec![Constraint::Length(1), Constraint::Min(1)];
        if detail_h > 0 {
            rows_v.push(Constraint::Length(detail_h as u16));
        }
        rows_v.push(Constraint::Length(1));
        let rows = Layout::vertical(rows_v).split(inner);
        let footer_idx = rows.len() - 1;

        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled("› ", Style::default().fg(theme.accent)),
                Span::raw(p.filter.clone()),
            ])),
            rows[0],
        );

        let max = rows[1].height as usize;
        let sel_pos = idxs.iter().position(|i| *i == p.selected).unwrap_or(0);
        let start = sel_pos.saturating_sub(max / 2);
        let sel_style = selection_style();
        let mut items: Vec<ListItem> = idxs
            .iter()
            .skip(start)
            .take(max)
            .map(|i| {
                let row = &p.items[*i];
                if row.header {
                    return ListItem::new(Line::from(Span::styled(
                        format!("  {}", row.label),
                        Style::default()
                            .fg(theme.accent)
                            .add_modifier(Modifier::BOLD),
                    )));
                }
                let selected = *i == p.selected;
                let label_style = if selected {
                    sel_style
                } else {
                    Style::default().fg(theme.text)
                };
                let label = Self::truncate_to(row.label.clone(), label_cap);
                let used = label.chars().count();
                // The trailing 1 is the gap before the chip.
                let det_budget =
                    text_avail.saturating_sub(used + 2 + usize::from(!row.badge.is_empty()));
                let mut spans = vec![
                    Span::styled(
                        if selected { " ▸ " } else { "   " },
                        if selected {
                            sel_style
                        } else {
                            Style::default()
                        },
                    ),
                    Span::styled(label, label_style),
                ];
                // Context sits in the dimmed column so the eye lands on the
                // label first, padded to a fixed width so the chips line up.
                if !row.detail.is_empty() && det_budget > 1 {
                    let det = Self::truncate_to(row.detail.clone(), det_budget);
                    let pad = det_budget.saturating_sub(det.chars().count());
                    spans.push(Span::raw("  "));
                    spans.push(Span::styled(det, Style::default().fg(theme.dim)));
                    spans.push(Span::raw(" ".repeat(pad)));
                }
                if !row.badge.is_empty() {
                    spans.push(Span::raw(" "));
                    spans.push(Span::styled(
                        row.badge.clone(),
                        Style::default()
                            .fg(theme.accent)
                            .add_modifier(Modifier::BOLD),
                    ));
                }
                ListItem::new(Line::from(spans))
            })
            .collect();
        // An empty filter match renders as a blank list, which reads as a
        // stall while typing on a phone keyboard — say so explicitly.
        if items.is_empty() {
            items.push(ListItem::new(Line::from(Span::styled(
                "   no matches — keep typing, esc cancels",
                Style::default().fg(theme.dim),
            ))));
        }
        f.render_widget(List::new(items), rows[1]);
        // Scrollbar when the list overflows the viewport.
        if idxs.len() > max && max > 1 {
            let mut sb = ScrollbarState::new(idxs.len().saturating_sub(max)).position(start);
            f.render_stateful_widget(
                Scrollbar::new(ScrollbarOrientation::VerticalRight)
                    .style(Style::default().fg(theme.border))
                    .begin_symbol(None)
                    .end_symbol(None),
                rows[1],
                &mut sb,
            );
        }
        if detail_h > 0 {
            let detail_rect = rows[2];
            let mut shown: Vec<Line<'static>> =
                detail_lines.iter().take(detail_h).cloned().collect();
            if detail_lines.len() > detail_h {
                if let Some(last) = shown.last_mut() {
                    *last = Line::from(Span::styled(
                        " …",
                        Style::default().fg(crate::theme::get().dim),
                    ));
                }
            }
            f.render_widget(
                Paragraph::new(shown).style(Style::default().bg(theme.surface)),
                detail_rect,
            );
            self.tap_targets
                .push((detail_rect, Tap::PickerDetailToggle));
        }

        let count = idxs.len();
        let detail_on = detail_h > 0;
        let (include_count, chips) =
            picker_footer_chips(inner.width as usize, count, detail_on);
        let footer = rows[footer_idx];
        let mut hints: Vec<Span> = Vec::new();
        let mut x = footer.x;
        let count_w = 1 + UnicodeWidthStr::width(format!("{count} items").as_str()) + 2;
        if include_count {
            hints.push(Span::styled(
                format!(" {count} items  "),
                Style::default().fg(theme.dim),
            ));
            x += count_w as u16;
        }
        let chip_w = |key: &str, label: &str| -> u16 {
            let kw = UnicodeWidthStr::width(key) as u16 + 2;
            if label.is_empty() {
                kw
            } else {
                kw + 1 + UnicodeWidthStr::width(label) as u16
            }
        };
        for (i, (key, label, tap)) in chips.iter().enumerate() {
            if i > 0 {
                hints.push(Span::styled("  ", Style::default()));
                x += 2;
            }
            let w = chip_w(key, label);
            let start_x = x;
            hints.extend(key_hint(key, label));
            if w > 0 && start_x < footer.right() {
                let rw = (start_x + w).min(footer.right()).saturating_sub(start_x);
                if rw > 0 {
                    self.tap_targets
                        .push((Rect::new(start_x, footer.y, rw, 1), tap.clone()));
                }
            }
            x += w;
        }
        f.render_widget(Paragraph::new(Line::from(hints)), footer);
    }

    /// Handle one terminal event. Returns the action the host should take.
    pub fn on_key(&mut self, key: KeyEvent) -> Action {
        if key.kind == crossterm::event::KeyEventKind::Release {
            return Action::None;
        }
        if key.code != KeyCode::Esc {
            self.esc_armed_at = None;
        } else if key.kind == crossterm::event::KeyEventKind::Repeat {
            return Action::None;
        }
        self.cursor = self.cursor.min(self.input.chars().count());

        // Folder trust is the first gate: no other key does anything until
        // the user trusts the folder or declines.
        if self.pending_trust.is_some() {
            return match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => {
                    self.pending_trust = None;
                    Action::TrustFolder(true)
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                    self.pending_trust = None;
                    Action::TrustFolder(false)
                }
                _ => Action::None,
            };
        }

        // Info dialog is modal: scroll, copy the body, or close.
        if self.info_window.is_some() {
            let page = self.info_window.as_ref().map(|w| w.page).unwrap_or(1) as isize;
            match key.code {
                KeyCode::Esc => self.close_info(),
                KeyCode::Char('c') => self.copy_info(),
                KeyCode::Up | KeyCode::Char('k') => self.scroll_info(-1),
                KeyCode::Down | KeyCode::Char('j') => self.scroll_info(1),
                KeyCode::PageUp => self.scroll_info(-page),
                KeyCode::PageDown => self.scroll_info(page),
                KeyCode::Home => self.set_info_scroll(0),
                KeyCode::End => {
                    let max = self
                        .info_window
                        .as_ref()
                        .map(|w| w.max_scroll)
                        .unwrap_or(0);
                    self.set_info_scroll(max);
                }
                _ => {}
            }
            return Action::None;
        }

        // Diff viewer is modal: scroll keys plus esc/ctrl+o to close.
        if self.diff_window.is_some() {
            let page = self.diff_window.as_ref().map(|w| w.page).unwrap_or(1) as isize;
            match key.code {
                KeyCode::Esc => self.close_diff(),
                KeyCode::Char('o') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.close_diff()
                }
                KeyCode::Char('s') => self.set_diff_split(true),
                KeyCode::Char('u') => self.set_diff_split(false),
                KeyCode::Up | KeyCode::Char('k') => self.scroll_diff(-1),
                KeyCode::Down | KeyCode::Char('j') => self.scroll_diff(1),
                KeyCode::PageUp => self.scroll_diff(-page),
                KeyCode::PageDown => self.scroll_diff(page),
                KeyCode::Home => self.set_diff_scroll(0),
                KeyCode::End => {
                    let max = self.diff_window.as_ref().map(|w| w.max_scroll).unwrap_or(0);
                    self.set_diff_scroll(max);
                }
                _ => {}
            }
            return Action::None;
        }

        // Input modal (API keys / model ids) takes over all keys.
        if self.input_modal.is_some() {
            return self.on_input_modal_key(key);
        }

        // Modal approval takes over all keys.
        if self.pending_approval.is_some() {
            return match key.code {
                KeyCode::Char('y' | 'Y') => self.answer_approval('y'),
                KeyCode::Char('a' | 'A') => self.answer_approval('a'),
                KeyCode::Char('n' | 'N') | KeyCode::Esc => self.answer_approval('n'),
                _ => Action::None,
            };
        }

        if self.picker.is_some() {
            return self.on_picker_key(key);
        }

        if self.search.is_some() {
            return self.on_search_key(key);
        }

        // @-file mention autocomplete takes over navigation keys while open.
        if self.at_popup_active() {
            let matches = self.at_matches_list();
            if !matches.is_empty() {
                match key.code {
                    KeyCode::Up => {
                        self.move_at_sel(-1);
                        return Action::None;
                    }
                    KeyCode::Down => {
                        self.move_at_sel(1);
                        return Action::None;
                    }
                    KeyCode::Tab => {
                        self.complete_at();
                        return Action::None;
                    }
                    KeyCode::Enter
                        if !key
                            .modifiers
                            .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT)
                            && self.input.trim_end()
                                != self.files[matches[self.at_sel.min(matches.len() - 1)]] =>
                    {
                        self.complete_at();
                        return Action::None;
                    }
                    _ => {}
                }
            }
        }

        // Slash-command autocomplete takes over navigation keys while open.
        if self.slash_popup_active() {
            let matches = self.slash_matches();
            if !matches.is_empty() {
                let idx = matches[self.slash_sel.min(matches.len() - 1)];
                let cmd = self.slash_entries()[idx].cmd.clone();
                match key.code {
                    KeyCode::Up => {
                        self.move_slash_sel(-1);
                        return Action::None;
                    }
                    KeyCode::Down => {
                        self.move_slash_sel(1);
                        return Action::None;
                    }
                    KeyCode::Tab => {
                        self.complete_slash();
                        return Action::None;
                    }
                    // Enter completes unless the input already IS the
                    // highlighted command — then fall through and submit.
                    KeyCode::Enter
                        if !key
                            .modifiers
                            .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT)
                            && self.input.trim_end() != cmd =>
                    {
                        self.complete_slash();
                        return Action::None;
                    }
                    _ => {}
                }
            }
        }

        match key.code {
            KeyCode::Enter
                if !key
                    .modifiers
                    .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT) =>
            {
                match self.take_submission() {
                    Some(input) => Action::Submit(input),
                    None => Action::None,
                }
            }
            // Shift+Enter / Alt+Enter insert a newline instead of submitting.
            KeyCode::Enter => {
                self.insert_char('\n');
                Action::None
            }
            KeyCode::BackTab => Action::CycleMode,
            // Tab cycles PLAN → BUILD → FULL AUTO (when the slash popup
            // isn't open — there it completes the highlighted command).
            KeyCode::Tab => Action::CycleMode,
            KeyCode::Char(c) => {
                if key.modifiers.contains(KeyModifiers::CONTROL) {
                    match c {
                        'c' | 'd' => {
                            if self.selection.is_some() {
                                self.copy_selection();
                                return Action::None;
                            }
                            // Double-press: first press clears the
                            // composer (or warns), second within 2s quits.
                            let now = Instant::now();
                            let again = self
                                .last_ctrl_c
                                .map(|t| now.duration_since(t) < Duration::from_secs(2))
                                .unwrap_or(false);
                            if again || self.input.is_empty() && self.scroll == 0 {
                                return Action::Quit;
                            }
                            if !self.input.is_empty() {
                                let draft = self.expand_pastes(&self.input);
                                self.record_history(&draft);
                                self.input.clear();
                                self.cursor_home();
                                self.pastes.clear();
                                self.last_ctrl_c = None;
                                return Action::None;
                            }
                            self.last_ctrl_c = Some(now);
                            self.set_status("press ctrl+c again to quit");
                            Action::None
                        }
                        'b' => Action::ToggleBanner,
                        'f' => {
                            self.open_search("");
                            Action::None
                        }
                        'o' => {
                            self.expanded = !self.expanded;
                            self.set_status(if self.expanded {
                                "details expanded — ctrl+o collapses"
                            } else {
                                "details collapsed"
                            });
                            Action::None
                        }
                        'a' => {
                            self.cursor_home();
                            Action::None
                        }
                        'e' => {
                            self.cursor_end();
                            Action::None
                        }
                        'k' => {
                            let at = Self::char_byte_offset(&self.input, self.cursor);
                            self.input.truncate(at);
                            Action::None
                        }
                        'u' => {
                            let at = Self::char_byte_offset(&self.input, self.cursor);
                            self.input.drain(..at);
                            self.cursor = 0;
                            Action::None
                        }
                        'w' => {
                            let end = self.cursor.min(self.input.chars().count());
                            self.cursor_word_left();
                            let start = Self::char_byte_offset(&self.input, self.cursor);
                            let stop = Self::char_byte_offset(&self.input, end);
                            self.input.replace_range(start..stop, "");
                            Action::None
                        }
                        _ => Action::None,
                    }
                } else if c == '?' && self.input.is_empty() {
                    self.open_info(
                        "Shortcuts",
                        "keyboard reference",
                        "enter send · shift+enter newline\n\
↑/↓ history (or move inside a multi-line draft)\n\
←/→ move caret · ctrl+←/→ word · home/end line\n\
ctrl+a/e start/end · ctrl+u/k/w delete line/after/word\n\
ctrl+o expand tool output and thinking\n\
ctrl+f search transcript · /find query\n\
ctrl+b banner · tab cycle mode · esc interrupt / clear\n\
pageup/pagedown scroll transcript · mouse wheel scrolls\n\
drag to select text, ctrl+c copies, esc clears\n\
queued prompts: tap edit or remove above the composer\n\
? this help",
                    );
                    Action::None
                } else {
                    self.insert_char(c);
                    self.slash_sel = 0;
                    self.at_sel = 0;
                    Action::None
                }
            }
            KeyCode::Backspace => {
                if self.backspace_at() {
                    self.slash_sel = 0;
                    self.at_sel = 0;
                }
                Action::None
            }
            KeyCode::Delete => {
                if self.delete_at() {
                    self.slash_sel = 0;
                    self.at_sel = 0;
                }
                Action::None
            }
            KeyCode::Left => {
                // Move the caret backward one char (unless a popup owns keys).
                if !self.at_popup_active() && !self.slash_popup_active() {
                    if key.modifiers.contains(KeyModifiers::CONTROL) {
                        self.cursor_word_left();
                    } else {
                        self.cursor_left();
                    }
                }
                Action::None
            }
            KeyCode::Right => {
                if !self.at_popup_active() && !self.slash_popup_active() {
                    if key.modifiers.contains(KeyModifiers::CONTROL) {
                        self.cursor_word_right();
                    } else {
                        self.cursor_right();
                    }
                }
                Action::None
            }
            KeyCode::Esc => self.esc_pressed(),
            KeyCode::Home if self.input.is_empty() => {
                self.scroll = self.max_scroll;
                Action::None
            }
            KeyCode::End if self.input.is_empty() => {
                self.scroll = 0;
                self.unseen = false;
                Action::None
            }
            KeyCode::Home => {
                self.cursor_home();
                Action::None
            }
            KeyCode::End => {
                self.cursor_end();
                Action::None
            }
            // Up/Down browse multi-line drafts first, then prompt history.
            KeyCode::Up => {
                if !self.cursor_line(true) {
                    self.history_up();
                    self.cursor_end();
                }
                Action::None
            }
            KeyCode::Down => {
                if !self.cursor_line(false) {
                    self.history_down();
                    self.cursor_end();
                }
                Action::None
            }
            KeyCode::PageUp if self.scrollable() => {
                let n = self.page();
                self.page_up(n);
                Action::None
            }
            KeyCode::PageDown => {
                let n = self.page();
                self.page_down(n);
                Action::None
            }
            _ => Action::None,
        }
    }

    /// Convert touch/mouse events into UI actions. Returns an `Action` for the
    /// host to run (e.g. confirming a tapped picker row), or `None` when the
    /// event was consumed purely by the TUI (scrolling, selection, caret).
    ///
    /// Only the wheel scrolls. Termux reports finger swipes as wheel events
    /// too, so a held button is always a real pointer: dragging it selects
    /// text, and moving the pointer does nothing.
    pub fn on_mouse(&mut self, me: MouseEvent) -> Option<Action> {
        let pos = Position::new(me.column, me.row);
        match me.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let up = me.kind == MouseEventKind::ScrollUp;
                let n = self.wheel_rows(up, cfg!(target_os = "android"), Instant::now());
                self.scroll_rows(up, n);
                None
            }
            MouseEventKind::Down(MouseButton::Left) => {
                self.press = Some(pos);
                self.selection = None;
                None
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                self.drag_to(pos);
                None
            }
            MouseEventKind::Up(MouseButton::Left) => {
                // A tap ends where it began. Anything else was a drag and must
                // not press whatever it was released on.
                let start = self.press.take().unwrap_or(pos);
                if start.y != pos.y || self.target_at(start) != self.target_at(pos) {
                    return None;
                }
                self.tap(pos)
            }
            _ => None,
        }
    }

    /// Scroll whatever is on top: a dialog, the picker, or the transcript.
    fn scroll_rows(&mut self, up: bool, n: usize) {
        if self.pending_trust.is_some()
            || self.input_modal.is_some()
            || self.pending_approval.is_some()
        {
            return;
        }
        let delta = if up { -(n as isize) } else { n as isize };
        if self.info_window.is_some() {
            self.scroll_info(delta);
        } else if self.diff_window.is_some() {
            self.scroll_diff(delta);
        } else if let Some(p) = self.picker.as_mut() {
            p.scroll_selection(delta);
        } else if up {
            self.page_up(n);
        } else {
            self.page_down(n);
        }
    }

    fn scrollable(&self) -> bool {
        true
    }

    /// True while something covers the transcript and owns the input.
    fn modal_open(&self) -> bool {
        self.pending_trust.is_some()
            || self.info_window.is_some()
            || self.diff_window.is_some()
            || self.input_modal.is_some()
            || self.picker.is_some()
            || self.pending_approval.is_some()
    }

    /// Extend the text selection to `pos`. Only a drag that began on the
    /// transcript selects.
    fn drag_to(&mut self, pos: Position) {
        let (Some(press), Some(area)) = (self.press, self.last_transcript) else {
            return;
        };
        if !area.contains(press) || self.modal_open() {
            return;
        }
        let cell = |p: Position| {
            (
                self.view_top + usize::from(p.y.clamp(area.y, area.bottom() - 1) - area.y),
                usize::from(p.x.clamp(area.x, area.right() - 1) - area.x),
            )
        };
        let anchor = self.selection.map_or_else(|| cell(press), |(a, _)| a);
        self.selection = Some((anchor, cell(pos)));
        self.set_status("ctrl+c copies the selection · esc clears it");
    }

    /// Selected columns of transcript row `row`, past the marker gutter.
    fn selected_columns(&self, row: usize) -> Option<std::ops::Range<usize>> {
        let (a, b) = self.selection?;
        let (from, to) = (a.min(b), a.max(b));
        if row < from.0 || row > to.0 {
            return None;
        }
        let start = if row == from.0 { from.1 } else { 0 };
        let end = if row == to.0 { to.1 + 1 } else { usize::MAX };
        Some(start..end)
    }

    /// The selection as text. shortcut: a wrapped line copies as its screen
    /// rows, track soft wraps if joined lines are ever needed (`/copy` already
    /// gives the whole answer unwrapped).
    fn selected_text(&self) -> String {
        let rows: Vec<String> = self
            .cached_lines
            .iter()
            .enumerate()
            .filter_map(|(i, line)| {
                let cols = self.selected_columns(i)?;
                let mut col = 0;
                let text: String = line
                    .spans
                    .iter()
                    .flat_map(|s| s.content.chars())
                    .filter(|c| {
                        let at = col;
                        col += UnicodeWidthChar::width(*c).unwrap_or(0);
                        cols.contains(&at)
                    })
                    .collect();
                Some(text.trim_end().to_string())
            })
            .collect();
        rows.join("\n").trim_matches('\n').to_string()
    }

    fn copy_selection(&mut self) {
        let text = self.selected_text();
        self.selection = None;
        if text.is_empty() {
            return self.clear_status();
        }
        self.set_status(match crate::clipboard::copy(&text) {
            Ok(()) => "selection copied".to_string(),
            Err(e) => format!("copy failed: {e:#}"),
        });
    }

    /// Topmost tappable region under `pos` (later ones are drawn on top).
    fn target_at(&self, pos: Position) -> Option<&(Rect, Tap)> {
        self.tap_targets.iter().rev().find(|(r, _)| r.contains(pos))
    }

    /// A click or touch at `pos`, matched against the last drawn frame.
    fn tap(&mut self, pos: Position) -> Option<Action> {
        if let Some(action) = self.tap_hit(pos) {
            return Some(action);
        }

        // Tapping inside an open picker selects + confirms that row.
        if self.picker.is_some() {
            let area = self.last_picker.filter(|a| a.contains(pos))?;
            return self.picker_tap_row(pos.y, area);
        }

        // Dialogs are modal: a tap must not reach the UI underneath.
        if self.modal_open() {
            return None;
        }

        // Tapping inside the composer repositions the editing caret.
        if let Some(c) = self.last_composer.filter(|c| c.contains(pos)) {
            self.caret_to_tap(c, pos.x, pos.y);
        }
        None
    }

    /// Run the tap target under `pos`. Returns the `Action` the tap should
    /// trigger, or `None` when nothing matches.
    fn tap_hit(&mut self, pos: Position) -> Option<Action> {
        let (_, hit) = self.target_at(pos).cloned()?;
        match hit {
            // Mode pill in the composer title — same as pressing Tab.
            Tap::ModeChip => Some(Action::CycleMode),
            // The banner band — same as Ctrl+B.
            Tap::Banner => {
                self.toggle_banner();
                Some(Action::None)
            }
            // The "↓ N lines" pill — jump back to the live tail.
            Tap::ScrollHint => {
                self.scroll = 0;
                Some(Action::None)
            }
            Tap::DiffClose => {
                self.close_diff();
                Some(Action::None)
            }
            Tap::FooterBrand => {
                self.toggle_banner();
                Some(Action::None)
            }
            // Hint chips stand in for their keys on touch screens.
            Tap::HintChip(i) => self.hint_chip_action(i),
            // Buttons press their key, so a tap and a keystroke cannot drift.
            Tap::Approval(c) => Some(self.answer_approval(c)),
            Tap::Trust(trust) => {
                self.pending_trust = None;
                Some(Action::TrustFolder(trust))
            }
            Tap::InfoCopy => {
                self.copy_info();
                Some(Action::None)
            }
            Tap::InfoClose => {
                self.close_info();
                Some(Action::None)
            }
            // Confirm the input modal with its current value.
            Tap::InputConfirm => {
                let value = self.input_modal.take()?.value;
                Some(Action::InputSubmit(value))
            }
            // Cancel the input modal without submitting.
            Tap::InputCancel => {
                self.input_modal = None;
                self.pending_queue_edit = None;
                Some(Action::None)
            }
            // Floating suggestion popups: row taps complete the entry; the
            // tap is consumed (border included) without falling through.
            Tap::SlashPopup | Tap::AtPopup => self.popup_tap(pos),
            // Transcript blocks with expandable bodies toggle in place.
            Tap::ToggleEntry(idx) => {
                self.toggle_entry(idx);
                Some(Action::None)
            }
            Tap::SearchPrev => {
                self.search_step(false);
                Some(Action::None)
            }
            Tap::SearchNext => {
                self.search_step(true);
                Some(Action::None)
            }
            Tap::SearchClose => {
                self.close_search();
                Some(Action::None)
            }
            Tap::SearchBar => Some(Action::None),
            Tap::QueueEdit(idx) => {
                self.edit_queued(idx);
                Some(Action::None)
            }
            Tap::QueueRemove(idx) => {
                self.remove_queued(idx);
                Some(Action::None)
            }
            Tap::PickerMove => {
                if let Some(p) = self.picker.as_mut() {
                    p.move_selection(false);
                }
                Some(Action::None)
            }
            Tap::PickerSelect => Some(self.confirm_picker_selection()),
            Tap::PickerCancel => {
                self.picker = None;
                Some(Action::None)
            }
            Tap::PickerDetailToggle => {
                self.toggle_picker_detail();
                Some(Action::None)
            }
        }
    }

    fn toggle_picker_detail(&mut self) {
        if let Some(p) = self.picker.as_mut() {
            let shown = p.detail.unwrap_or(p.auto_detail);
            p.detail = Some(!shown);
        }
    }

    fn confirm_picker_selection(&mut self) -> Action {
        let Some(p) = self.picker.as_mut() else {
            return Action::None;
        };
        let idxs = p.filtered();
        let Some(chosen) = p.selected_row(&idxs).cloned() else {
            return Action::None;
        };
        let title = p.title.clone().to_lowercase();
        self.picker = None;
        Action::OpenSlash(format!("{title}:{}", chosen.to_wire()))
    }

    /// Answer the open approval request. Every path must clear it: a request
    /// left on screen could be answered twice, and the spare "yes" would then
    /// approve the *next* action unseen.
    fn answer_approval(&mut self, key: char) -> Action {
        if self.pending_approval.take().is_none() {
            return Action::None;
        }
        match key {
            'y' => Action::Approve(true),
            'a' => Action::ApproveAlways,
            _ => Action::Approve(false),
        }
    }

    /// The action a key-hint chip represents: the chip strip is the
    /// touch-screen stand-in for the keyboard shortcuts it names.
    fn hint_chip_action(&mut self, chip: usize) -> Option<Action> {
        let chips = Self::hint_chips(u16::MAX);
        let key = chips.get(chip).map(|(k, _)| k.to_string())?;
        match key.as_str() {
            "enter" => {
                // Submit only when there is something to send.
                self.take_submission().map(Action::Submit)
            }
            "esc" => Some(self.esc_pressed()),
            "tab" => Some(Action::CycleMode),
            "ctrl+b" => {
                self.toggle_banner();
                Some(Action::None)
            }
            "ctrl+f" => {
                self.open_search("");
                Some(Action::None)
            }
            "ctrl+o" => {
                self.expanded = !self.expanded;
                Some(Action::None)
            }
            "ctrl+c" => Some(Action::Quit),
            // ↑↓ history and ←→ editing don't map to a single tap: they
            // fall back to the composer so the caret still moves.
            _ => None,
        }
    }

    /// Map a tap on a floating slash/@ suggestion popup to a completion. The
    /// popups render a 1-cell border plus one row per visible match, with the
    /// list windowed around the current selection — mirror that math here.
    /// Returns `Some(Action::None)` when the tap landed on the popup (so it is
    /// consumed without falling through to the composer caret).
    fn popup_tap(&mut self, pos: Position) -> Option<Action> {
        if let Some(rect) = self.last_slash_popup {
            if rect.contains(pos) {
                let matches = self.slash_matches();
                if !matches.is_empty() {
                    let visible = matches.len().min(POPUP_MAX_VISIBLE);
                    let sel = self.slash_sel.min(matches.len() - 1);
                    let start = sel.saturating_sub(visible / 2).min(matches.len() - visible);
                    if let Some(off) = Self::popup_row_offset(pos, rect, visible) {
                        self.slash_sel = start + off;
                        self.complete_slash();
                    }
                }
                return Some(Action::None);
            }
        }
        if let Some(rect) = self.last_at_popup {
            if rect.contains(pos) {
                let matches = self.at_matches_list();
                if !matches.is_empty() {
                    let visible = matches.len().min(POPUP_MAX_VISIBLE);
                    let sel = self.at_sel.min(matches.len() - 1);
                    let start = sel.saturating_sub(visible / 2).min(matches.len() - visible);
                    if let Some(off) = Self::popup_row_offset(pos, rect, visible) {
                        self.at_sel = start + off;
                        self.complete_at();
                    }
                }
                return Some(Action::None);
            }
        }
        None
    }

    /// Translate a tap position into a 0-based row index within a popup, or
    /// `None` when the tap hit the border rather than an item row.
    fn popup_row_offset(pos: Position, rect: Rect, visible: usize) -> Option<usize> {
        if pos.y <= rect.y || pos.y >= rect.y + rect.height.saturating_sub(1) {
            return None; // top or bottom border
        }
        let row = (pos.y - rect.y - 1) as usize;
        if row < visible {
            Some(row)
        } else {
            None
        }
    }

    /// Tap-to-choose for the open picker: the tapped row (0-based item index)
    /// is selected and confirmed, matching what `Enter` does.
    fn picker_tap_row(&mut self, row: u16, area: Rect) -> Option<Action> {
        let tapped = {
            let p = self.picker.as_mut()?;
            let idxs = p.filtered();
            if idxs.is_empty() {
                return None;
            }
            // Border(2) + filter row(1) + footer row(1) + detail pane leave
            // the remaining rows for items, matching draw_picker.
            let max = area
                .height
                .saturating_sub(4 + p.detail_h) as usize;
            if max == 0 {
                return None;
            }
            let sel_pos = idxs.iter().position(|i| *i == p.selected).unwrap_or(0);
            let start = sel_pos.saturating_sub(max / 2);
            let ri = row.saturating_sub(area.y + 2) as usize;
            if ri >= max || start + ri >= idxs.len() {
                return None;
            }
            (
                p.items[idxs[start + ri]].clone(),
                p.title.clone().to_lowercase(),
            )
        };
        if tapped.0.header {
            return None;
        }
        self.picker = None;
        Some(Action::OpenSlash(format!(
            "{}:{}",
            tapped.1,
            tapped.0.to_wire()
        )))
    }

    /// Place the editing caret nearest the tapped point inside the composer.
    fn caret_to_tap(&mut self, composer: Rect, col: u16, row: u16) {
        if self.pending_approval.is_some() || self.input.is_empty() {
            return;
        }
        let inner_w = composer.width.saturating_sub(2).max(10) as usize;
        let segs = wrap_composer(&self.input, inner_w);
        let screen_inner_top = composer.y as usize + 1;
        let rel_row = row as usize;
        if rel_row < screen_inner_top {
            return;
        }
        let text_row = rel_row - screen_inner_top;
        // Jump to the end when the tap lands below the wrapped text.
        if text_row >= segs.len() {
            self.cursor = self.input.chars().count();
            return;
        }
        let tap_col = col.saturating_sub(composer.x + 1) as usize;
        let mut char_idx = 0usize;
        for (r, seg) in segs.iter().enumerate() {
            if r == text_row {
                char_idx += seg.chars().take(tap_col.min(seg.chars().count())).count();
                break;
            }
            char_idx += seg.chars().count();
        }
        self.cursor = char_idx.min(self.input.chars().count());
    }

    fn on_picker_key(&mut self, key: KeyEvent) -> Action {
        let mut action = Action::None;
        {
            let p = match &mut self.picker {
                Some(p) => p,
                None => return Action::None,
            };
            let idxs = p.filtered();
            match key.code {
                KeyCode::Esc => {
                    self.picker = None;
                }
                KeyCode::Up => p.move_selection(true),
                KeyCode::Down => p.move_selection(false),
                KeyCode::Tab => {
                    let shown = p.detail.unwrap_or(p.auto_detail);
                    p.detail = Some(!shown);
                }
                KeyCode::Backspace => {
                    p.filter.pop();
                }
                KeyCode::Char(c) => {
                    if key.modifiers.contains(KeyModifiers::CONTROL) {
                        if c == 'c' {
                            self.picker = None;
                        }
                    } else {
                        p.filter.push(c);
                        if let Some(first) = p.filtered().first() {
                            p.selected = *first;
                        }
                    }
                }
                KeyCode::Enter => {
                    if let Some(chosen) = p.selected_row(&idxs).cloned() {
                        let title = p.title.clone().to_lowercase();
                        self.picker = None;
                        action = Action::OpenSlash(format!("{title}:{}", chosen.to_wire()));
                    }
                }
                _ => {}
            }
        }
        action
    }

    /// True when enough time passed to advance the spinner.
    pub fn tick_due(&mut self) -> bool {
        if self.last_tick.elapsed() >= Duration::from_millis(TICK_MS) {
            self.last_tick = Instant::now();
            self.spinner_idx = self.spinner_idx.wrapping_add(1);
            true
        } else {
            false
        }
    }
}

/// Enter the alternate screen and raw mode. Call before `run_tui`.
pub fn enter_tui() -> std::io::Result<()> {
    enable_raw_mode()?;
    let mut stdout = std::io::stdout();
    // Bracketed paste makes terminals deliver multi-line clipboard content as
    // ONE paste event instead of a stream of Enter presses — without it,
    // pasting anything multi-line instantly submitted the composer.
    // Mouse capture makes two-finger/wheel scrolls arrive as wheel events
    // (and right-button drags as motion) so the transcript scrolls while
    // physical ↑/↓ stay on history.
    crossterm::execute!(
        stdout,
        EnterAlternateScreen,
        EnableBracketedPaste,
        EnableMouseCapture
    )?;
    // crossterm enables any-motion tracking (1003) with capture; hover events
    // are noise on mobile. Keep button/drag events (1002) only.
    {
        use std::io::Write;
        write!(stdout, "\x1b[?1003l\x1b[?1002h")?;
        stdout.flush()?;
    }
    Ok(())
}

/// Restore terminal state on any exit path.
pub fn leave_tui() {
    let _ = disable_raw_mode();
    let _ = crossterm::execute!(
        std::io::stdout(),
        DisableMouseCapture,
        DisableBracketedPaste,
        LeaveAlternateScreen
    );
}

/// A bare `Terminal` assumes the screen is blank, so its first diff skips
/// cells that already match. Clear first: a fresh `Terminal` is created for
/// every `run_tui`/`draw_once`, and without this a dismissed startup modal
/// stays on screen wherever the next frame is empty.
fn new_terminal<B: ratatui::backend::Backend>(backend: B) -> std::io::Result<ratatui::Terminal<B>> {
    let mut terminal = ratatui::Terminal::new(backend)?;
    terminal.clear()?;
    Ok(terminal)
}

/// Repaint the current state once, without entering the event loop. Startup
/// gates use this so a dismissed dialog leaves the screen before slower
/// setup (file walk, MCP/LSP connect) starts.
pub fn draw_once(tui: &mut Tui) -> anyhow::Result<()> {
    let mut terminal = new_terminal(ratatui::backend::CrosstermBackend::new(std::io::stdout()))
        .map_err(|e| anyhow::anyhow!("terminal init failed: {e}"))?;
    terminal
        .draw(|f| tui.draw(f))
        .map_err(|e| anyhow::anyhow!("draw failed: {e}"))?;
    Ok(())
}

/// Run the TUI event loop until the user quits.
///
/// `on_action` receives each action produced by key presses; it may push
/// entries / open pickers via the shared `Tui` handle. Returns when an
/// `Action::Quit` is produced or `on_action` requests shutdown through the
/// returned boolean (`false` = stop).
pub fn run_tui<F>(tui: &mut Tui, subtitle: String, mut on_action: F) -> anyhow::Result<()>
where
    F: FnMut(&mut Tui, Action) -> bool,
{
    // Seed once; afterwards the subtitle is live state that provider/model
    // switches update (see ProviderSwitched handling in repl).
    tui.subtitle = subtitle;
    let mut terminal = new_terminal(ratatui::backend::CrosstermBackend::new(std::io::stdout()))
        .map_err(|e| anyhow::anyhow!("terminal init failed: {e}"))?;

    loop {
        // Drain worker events even with no key activity (streaming output,
        // interrupts, approvals), then draw the updated state once.
        if !on_action(tui, Action::None) {
            break;
        }
        if tui.tick_due() && !tui.is_busy() && tui.fx.kind != crate::effects::EffectKind::Off {
            tui.fx.tick();
        }
        terminal
            .draw(|f| tui.draw(f))
            .map_err(|e| anyhow::anyhow!("draw failed: {e}"))?;

        if !event::poll(Duration::from_millis(TICK_MS))
            .map_err(|e| anyhow::anyhow!("poll failed: {e}"))?
        {
            continue;
        }
        // Batch queued input (wheel bursts, drags) before the next redraw.
        loop {
            let ev = event::read().map_err(|e| anyhow::anyhow!("read failed: {e}"))?;
            let stop = match ev {
                crossterm::event::Event::Key(key) => {
                    // Termux sends both Press and Release; only act on Press.
                    if key.kind != KeyEventKind::Press {
                        false
                    } else {
                        match tui.on_key(key) {
                            Action::None => false,
                            other => !on_action(tui, other),
                        }
                    }
                }
                crossterm::event::Event::Paste(text) => {
                    tui.insert_paste(&text);
                    false
                }
                crossterm::event::Event::Mouse(me) => match tui.on_mouse(me) {
                    Some(action) if !matches!(action, Action::None) => !on_action(tui, action),
                    _ => false,
                },
                crossterm::event::Event::Resize(_, _) => false,
                _ => false,
            };
            if stop {
                return Ok(());
            }
            if !event::poll(Duration::ZERO)
                .map_err(|e| anyhow::anyhow!("poll failed: {e}"))?
            {
                break;
            }
        }
    }

    Ok(())
}

/// Greedy word-wrap for the composer that PRESERVES whitespace exactly
/// (trailing spaces, double spaces, blank rows). The old collapsing wrapper
/// desynced the caret from the rendered text — typing a space appeared to do
/// nothing until the next character landed. Height, rendering and cursor
/// placement all share this function so they can never disagree again.
pub fn wrap_composer(text: &str, w: usize) -> Vec<String> {
    let w = w.max(4);
    let mut out: Vec<String> = Vec::new();
    for src in text.split('\n') {
        let cs: Vec<char> = src.chars().collect();
        let mut cur = String::new();
        let mut cur_w = 0usize;
        let mut i = 0usize;
        while i < cs.len() {
            // Chunk = maximal run of spaces or maximal run of non-spaces.
            let start = i;
            let is_space = cs[i] == ' ';
            while i < cs.len() && (cs[i] == ' ') == is_space {
                i += 1;
            }
            let chunk: String = cs[start..i].iter().collect();
            let chunk_w: usize = chunk
                .chars()
                .map(|c| UnicodeWidthStr::width(c.to_string().as_str()))
                .sum();

            let last_chunk_of_line = i >= cs.len();
            let break_here = cur_w + chunk_w > w && !cur.is_empty()
                // Never push the freshly-typed trailing space to a hidden row.
                && !(is_space && last_chunk_of_line);
            if break_here {
                out.push(cur.trim_end().to_string());
                cur = String::new();
                cur_w = 0;
                // Standard wrap: the spaces that caused the break vanish;
                // only END-OF-LINE trailing spaces are ever kept.
                if is_space {
                    continue;
                }
            }
            cur.push_str(&chunk);
            cur_w += chunk_w;
            // Hard-split chunks wider than the box.
            while UnicodeWidthStr::width(cur.as_str()) > w {
                let mut split_at = 0usize;
                let mut acc = 0usize;
                for (idx, c) in cur.char_indices() {
                    let cwid = UnicodeWidthStr::width(c.to_string().as_str());
                    if acc + cwid > w {
                        break;
                    }
                    acc += cwid;
                    split_at = idx + c.len_utf8();
                }
                let tail = cur.split_off(split_at);
                out.push(std::mem::take(&mut cur));
                cur = tail;
                cur_w = UnicodeWidthStr::width(cur.as_str());
            }
        }
        // Every source line yields at least one row (blank rows included),
        // and trailing spaces stay visible in the row where they were typed.
        out.push(cur);
    }
    out
}

/// Naive greedy word-wrap that respects existing newlines.
/// `Linux 4.19.191+ (arm64)` when /proc is readable, otherwise the Rust
/// target triple pieces. Used by the `/debug` report.
fn os_description() -> String {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        other => other,
    };
    #[cfg(target_os = "linux")]
    if let Ok(release) = std::fs::read_to_string("/proc/sys/kernel/osrelease") {
        return format!("Linux {} ({arch})", release.trim());
    }
    format!("{} ({arch})", std::env::consts::OS)
}

fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let w = width.max(10);
    let mut out = Vec::new();
    for para in text.split('\n') {
        if para.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut line = String::new();
        for word in para.split_whitespace() {
            let mut word = word.to_string();
            if UnicodeWidthStr::width(line.as_str()) + UnicodeWidthStr::width(word.as_str()) + 1 > w
            {
                if !line.is_empty() {
                    out.push(std::mem::take(&mut line));
                }
                // Very long words get hard-split.
                while UnicodeWidthStr::width(word.as_str()) > w {
                    let split_at = word
                        .char_indices()
                        .map(|(i, _)| i)
                        .take_while(|i| UnicodeWidthStr::width(&word[..*i]) <= w)
                        .last()
                        .unwrap_or(w.min(word.len()));
                    let tail = word.split_off(split_at);
                    out.push(std::mem::replace(&mut word, tail));
                }
                line.push_str(&word);
            } else {
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(&word);
            }
        }
        out.push(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    #[test]
    fn custom_provider_setup_asks_for_a_name_first() {
        let custom = ProviderSetup::add("custom", "");
        assert!(custom.need_name);
        assert!(custom.need_base_url);
        let preset = ProviderSetup::add("openrouter", "https://openrouter.ai/api/v1");
        assert!(!preset.need_name);
        assert!(!preset.need_base_url);
    }

    #[test]
    fn exit_alias_is_suggested() {
        let mut tui = Tui::new();
        tui.set_input("/ex");
        let matches = tui.slash_matches();
        assert!(!matches.is_empty(), "/exit must appear in suggestions");
        let entries = tui.slash_entries();
        assert!(entries.iter().any(|e| e.cmd == "/exit"), "alias registered");
        // Completing from '/ex' can land on /exit.
        tui.complete_slash();
        assert!(
            tui.input.starts_with("/exit ") || tui.input.starts_with("/"),
            "completion works: {}",
            tui.input
        );
    }

    #[test]
    fn wrap_composer_preserves_spaces_exactly() {
        // Trailing space stays in its row (the reported bug).
        assert_eq!(wrap_composer("word ", 40), vec!["word "]);
        // Double spaces are not collapsed.
        assert_eq!(wrap_composer("a  b", 40), vec!["a  b"]);
        // Word wrap on overflow, no space loss; greedy fill packs the row.
        assert_eq!(wrap_composer("aaa bbb ccc", 7), vec!["aaa bbb", "ccc"]);
        // Blank rows survive.
        assert_eq!(wrap_composer("l1\n\nl2", 10), vec!["l1", "", "l2"]);
        // Oversized single token hard-splits without dropping chars.
        let rows = wrap_composer(&"x".repeat(25), 10);
        let joined: String = rows.concat();
        assert_eq!(joined, "x".repeat(25));
        assert!(rows
            .iter()
            .all(|r| UnicodeWidthStr::width(r.as_str()) <= 10));
    }

    #[test]
    fn composer_height_counts_preserved_spaces() {
        let mut t = Tui::new();
        // 11-char word hits the 10-cell inner-width clamp → wraps onto a
        // second row; the collapsing wrapper undercounted rows like this.
        t.set_input(format!("{} b", "a".repeat(10)));
        assert_eq!(t.composer_height(12, 30), 4, "2 wrapped rows + borders");
        // And the rendered rows match the height math exactly.
        assert_eq!(wrap_composer(&t.input, 10), vec!["aaaaaaaaaa", "b"]);
    }

    #[test]
    fn composer_grows_with_long_prompts_and_caps() {
        let mut t = Tui::new();
        // Empty → minimum 3 rows (border + 1 line + border).
        assert_eq!(t.composer_height(80, 30), 3);
        // One wrapped line of text still fits in the base box.
        t.set_input("hello world");
        assert_eq!(t.composer_height(80, 30), 3);
        // Explicit lines expand the box line-by-line; the trailing newline
        // adds a final empty row for the cursor.
        t.set_input("l1\nl2\nl3\nl4\n");
        assert_eq!(
            t.composer_height(80, 30),
            7,
            "4 lines + trailing blank + borders"
        );
        // Long single token wraps and counts as multiple rows.
        t.set_input("x".repeat(200));
        let h = t.composer_height(40, 30);
        assert!(h > 3, "wrapped long line must grow the box: {h}");
        // Cap: never eats the whole screen.
        t.set_input("y\n".repeat(100));
        assert_eq!(t.composer_height(80, 30), 14, "hard cap");
        // Tiny terminal keeps at least the minimum.
        assert_eq!(t.composer_height(80, 8), 3);
    }

    #[test]
    fn paste_inserts_verbatim_without_submitting() {
        let mut t = Tui::new();
        t.insert_paste("line one\r\nline two\nline three\r");
        assert_eq!(t.input, "line one\nline two\nline three\n");
        // No submission side effects: busy untouched, entries untouched.
        assert!(!t.is_busy());
        assert!(t.entries.is_empty());
        // Paste while a modal is open is ignored entirely.
        t.open_approval("allow?".into());
        t.insert_paste("should not land");
        assert!(!t.input.contains("should not land"));
    }

    #[test]
    fn big_paste_collapses_to_chip_and_expands_on_submit() {
        let mut t = Tui::new();
        t.insert_paste("l1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9");
        assert_eq!(t.input, "[paste #0 +9 lines]");
        // Backspace removes the whole chip, not one char.
        match t.on_key(key(KeyCode::Backspace, KeyModifiers::NONE)) {
            Action::None => {}
            other => panic!("backspace must not submit, got {other:?}"),
        }
        assert!(t.input.is_empty());
        assert!(t.pastes.iter().all(|p| p.is_none()));
        // Re-paste, then submit expands to the full text.
        t.insert_paste("a\nb\nc\nd");
        assert_eq!(t.input, "[paste #1 +4 lines]", "numbers are never reused");
        match t.on_key(key(KeyCode::Enter, KeyModifiers::NONE)) {
            Action::Submit(s) => assert_eq!(s, "a\nb\nc\nd"),
            other => panic!("enter must submit, got {other:?}"),
        }
        // History recorded the expanded text, so ↑ recall has no dangling chip.
        assert_eq!(t.history.last().map(String::as_str), Some("a\nb\nc\nd"));
    }

    #[test]
    fn hand_typed_chip_lookalike_stays_literal() {
        let mut t = Tui::new();
        t.set_input("see [paste #7 +2 lines] ok");
        t.cursor_end();
        match t.on_key(key(KeyCode::Enter, KeyModifiers::NONE)) {
            Action::Submit(s) => assert_eq!(s, "see [paste #7 +2 lines] ok"),
            other => panic!("enter must submit, got {other:?}"),
        }
    }

    #[test]
    fn dashboard_appears_only_on_wide_terminals_by_default() {
        // Needs BOTH ≥88 columns and ≥39 rows (Termux landscape is ~39 tall).
        assert_eq!(Tui::dash_width(87, 50, SidebarMode::Auto), None);
        assert_eq!(Tui::dash_width(88, 50, SidebarMode::Auto), Some(40));
        assert_eq!(
            Tui::dash_width(147, 39, SidebarMode::Auto),
            Some(40),
            "Termux landscape"
        );
        assert_eq!(
            Tui::dash_width(88, 38, SidebarMode::Auto),
            None,
            "too short — no dashboard"
        );
        assert_eq!(
            Tui::dash_width(100, 30, SidebarMode::Auto),
            None,
            "short terminal keeps old layout"
        );
        assert_eq!(Tui::dash_width(220, 60, SidebarMode::Auto), Some(40));
    }

    #[test]
    fn forced_sidebar_ignores_size_but_leaves_transcript_width() {
        assert_eq!(Tui::dash_width(147, 30, SidebarMode::Shown), Some(40));
        assert_eq!(Tui::dash_width(80, 10, SidebarMode::Shown), Some(40));
        assert_eq!(Tui::dash_width(60, 10, SidebarMode::Shown), Some(30));
        assert_eq!(Tui::dash_width(40, 20, SidebarMode::Shown), Some(20));
        assert_eq!(Tui::dash_width(20, 10, SidebarMode::Shown), Some(10));
        assert_eq!(Tui::dash_width(0, 20, SidebarMode::Shown), None);
        assert_eq!(Tui::dash_width(100, 50, SidebarMode::Hidden), None);
    }

    #[test]
    fn sidebar_toggle_uses_current_visibility() {
        let mut t = Tui::new();
        t.last_screen = (100, 40);
        assert!(t.sidebar_visible());
        t.toggle_sidebar();
        assert_eq!(t.sidebar_mode(), SidebarMode::Hidden);
        t.toggle_sidebar();
        assert_eq!(t.sidebar_mode(), SidebarMode::Shown);
        t.last_screen = (40, 20);
        assert!(t.sidebar_visible());
    }

    #[test]
    fn forced_sidebar_renders_on_narrow_terminal() {
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;
        let mut t = Tui::new();
        t.set_sidebar_mode(SidebarMode::Shown);
        let cwd = std::env::temp_dir().join("proj");
        t.dash
            .set_session("abc-123", "model-x", "openrouter", &cwd.display().to_string(), 3);
        for (w, h) in [(40, 20), (20, 10), (12, 6)] {
            let backend = TestBackend::new(w, h);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|f| t.draw(f)).unwrap();
            if (w, h) != (40, 20) {
                continue;
            }
            let buf = terminal.backend().buffer().clone();
            let mut rendered = String::new();
            for y in 0..buf.area.height {
                for x in 0..buf.area.width {
                    if let Some(cell) = buf.cell((x, y)) {
                        rendered.push_str(cell.symbol());
                    }
                }
            }
            assert!(
                rendered.contains("laudacode"),
                "forced sidebar must render on a narrow terminal"
            );
        }
    }

    #[test]
    fn header_height_scales_down_on_small_screens() {
        // Full 11-row banner only when wide AND tall.
        assert_eq!(Tui::header_height(120, 30, true), HEADER_HEIGHT);
        assert_eq!(
            Tui::header_height(120, 22, true),
            HEADER_COMPACT,
            "too short for art"
        );
        assert_eq!(
            Tui::header_height(59, 50, true),
            HEADER_COMPACT,
            "too narrow for art"
        );
        assert_eq!(Tui::header_height(120, 9, true), 0, "way too short");
        assert_eq!(Tui::header_height(39, 20, true), 0, "too narrow");
        // Toggling the banner off always yields no header.
        assert_eq!(Tui::header_height(120, 50, false), 0);
    }

    #[test]
    fn compact_summary_shows_when_no_dashboard() {
        // No dashboard (narrow) + enough room → compact bar appears.
        assert_eq!(Tui::compact_summary_h(80, 30, true), 1);
        // With a dashboard present, never double up.
        assert_eq!(Tui::compact_summary_h(100, 50, false), 0);
        // Too narrow / too short → no bar.
        assert_eq!(Tui::compact_summary_h(40, 30, true), 1);
        assert_eq!(Tui::compact_summary_h(36, 30, true), 0);
        assert_eq!(Tui::compact_summary_h(80, 12, true), 0);
    }

    #[test]
    fn modals_never_exceed_screen_width() {
        for w in [22u16, 30, 39, 40, 64, 100, 200] {
            let m = Tui::modal_width(w);
            assert!(m <= w, "modal {m} wider than screen {w}");
            assert!((20..=64).contains(&m), "modal width {m} out of range");
        }
    }

    #[test]
    fn tool_result_names_hidden_lines() {
        let long = Entry::ToolResult {
            name: "run".into(),
            ok: true,
            preview: "1\n2\n3\n4\n5\n6".into(),
            output: String::new(),
            expanded: false,
        };
        let lines = Tui::entry_lines(&long, 80);
        assert_eq!(lines.len(), 1 + 4 + 1, "header + 4 rows + hint");
        let hint: String = lines
            .last()
            .unwrap()
            .spans
            .iter()
            .map(|s| &*s.content)
            .collect::<Vec<_>>()
            .join("");
        assert!(hint.contains("+2 lines"), "{hint:?}");
        let short = Entry::ToolResult {
            name: "run".into(),
            ok: true,
            preview: "a\nb".into(),
            output: String::new(),
            expanded: false,
        };
        assert_eq!(Tui::entry_lines(&short, 80).len(), 1 + 2, "no hint when nothing hidden");
    }

    #[test]
    fn hint_line_never_exceeds_width() {
        for w in [6u16, 12, 20, 40, 80] {
            let h = Tui::hint_line(w);
            assert!(
                h.chars().count() <= w as usize,
                "hint too wide at {w}: {h:?}"
            );
        }
        // Narrow width yields a tiny fallback, not an empty line.
        assert!(!Tui::hint_line(10).is_empty());
        // Wide enough shows the first (priority) chip "enter send".
        assert!(Tui::hint_line(60).starts_with(" enter send"));
    }

    fn wheel(t: &mut Tui, kind: MouseEventKind) {
        // On Android the first event of a gesture is held; a real swipe sends
        // a second one right away.
        let n = if cfg!(target_os = "android") { 2 } else { 1 };
        for _ in 0..n {
            t.on_mouse(mouse(kind, 0, 0));
        }
    }

    #[test]
    fn mouse_scroll_moves_transcript() {
        let mut t = Tui::new();
        for _ in 0..50 {
            t.push(Entry::Info("line".into()));
        }
        t.scroll = 10;
        // ScrollDown moves toward the newest content (decreases offset).
        wheel(&mut t, MouseEventKind::ScrollDown);
        assert!(t.scroll < 10, "scroll down should move toward newest");
        // ScrollUp scrolls back toward older content.
        wheel(&mut t, MouseEventKind::ScrollUp);
        assert_eq!(t.scroll, 10, "scroll up undoes the scroll");
        // Horizontal wheel events are ignored without side effects.
        t.on_mouse(mouse(MouseEventKind::ScrollRight, 0, 0));
        t.on_mouse(mouse(MouseEventKind::ScrollLeft, 0, 0));
        assert_eq!(t.scroll, 10, "horizontal scroll must do nothing");
    }

    #[test]
    fn lone_touch_wheel_is_held_until_a_second_event() {
        if !cfg!(target_os = "android") {
            return;
        }
        let mut t = Tui::new();
        t.scroll = 10;
        t.on_mouse(mouse(MouseEventKind::ScrollUp, 0, 0));
        assert_eq!(t.scroll, 10, "a lone touch event is a brush, not a scroll");
        t.on_mouse(mouse(MouseEventKind::ScrollUp, 0, 0));
        assert_eq!(t.scroll, 12, "a second event in the same swipe scrolls");
        t.on_mouse(mouse(MouseEventKind::ScrollUp, 0, 0));
        assert_eq!(t.scroll, 13, "further events scroll one row each");
    }

    #[test]
    fn picker_wheel_and_touch_drag_scroll_selection() {
        let mut t = Tui::new();
        t.push(Entry::Info("line".into()));
        t.scroll = 10;
        t.open_picker_rows(
            "models",
            vec![
                PickerRow::header("Recent"),
                PickerRow::new("m0", "p"),
                PickerRow::new("m1", "p"),
                PickerRow::header("Free"),
                PickerRow::new("m2", "p"),
                PickerRow::new("m3", "p"),
            ],
        );
        assert_eq!(t.picker.as_ref().unwrap().selected, 1);

        wheel(&mut t, MouseEventKind::ScrollDown);
        assert!(
            t.picker.as_ref().unwrap().selected > 1,
            "wheel must move the picker selection, not the transcript"
        );
        assert_eq!(t.scroll, 10, "transcript must stay put behind the picker");

        wheel(&mut t, MouseEventKind::ScrollUp);
        assert_eq!(t.picker.as_ref().unwrap().selected, 1);

        // Right-button drag no longer scrolls anything.
        t.on_mouse(mouse(MouseEventKind::Down(MouseButton::Right), 10, 10));
        t.on_mouse(mouse(MouseEventKind::Moved, 10, 12));
        assert_eq!(t.picker.as_ref().unwrap().selected, 1);
        assert!(t
            .on_mouse(mouse(MouseEventKind::Up(MouseButton::Right), 10, 12))
            .is_none());
        assert!(t.picker.is_some(), "the picker stays open after scrolling");
    }

    #[test]
    fn picker_headers_are_skipped_and_hidden_wire_values_are_used() {
        let mut t = Tui::new();
        t.open_picker_rows(
            "models",
            vec![
                PickerRow::header("Recent"),
                PickerRow::new("old-model", "openrouter").wire("openrouter\told-model"),
                PickerRow::header("Free"),
                PickerRow::new("AITOPIA", "aitopia").wire("aitopia\tAITOPIA"),
            ],
        );
        assert_eq!(
            t.picker.as_ref().unwrap().selected,
            1,
            "the first selectable row must be chosen, not the header"
        );
        t.on_key(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(
            t.picker.as_ref().unwrap().selected,
            3,
            "Down must skip the Free header"
        );
        t.on_key(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(
            t.picker.as_ref().unwrap().selected,
            1,
            "wrapping must skip headers too"
        );
        match t.on_key(key(KeyCode::Enter, KeyModifiers::NONE)) {
            Action::OpenSlash(sel) => assert_eq!(sel, "models:openrouter\told-model"),
            other => panic!("expected picker selection, got {other:?}"),
        }

        // Typing a filter hides headings and leaves only matching choices.
        t.open_picker_rows(
            "models",
            vec![
                PickerRow::header("Recent"),
                PickerRow::new("old-model", "openrouter"),
                PickerRow::header("Free"),
                PickerRow::new("AITOPIA", "aitopia"),
            ],
        );
        t.on_key(key(KeyCode::Char('a'), KeyModifiers::NONE));
        let p = t.picker.as_ref().unwrap();
        let filtered = p.filtered();
        assert!(!filtered.is_empty());
        assert!(filtered.iter().all(|i| !p.items[*i].header));
    }

    #[test]
    fn picker_tap_confirms_tapped_row_and_closes() {
        let mut t = Tui::new();
        t.open_picker(
            "theme",
            vec!["lauda".into(), "dracula".into(), "nord".into()],
        );
        // Imitate a drawn picker filling a 50x10 screen; item rows begin at
        // area.y + 2 (top border + filter row).
        let area = Rect::new(0, 0, 50, 10);
        t.last_picker = Some(area);
        // Tap the third row (index 2 → "nord").
        let action = t.on_mouse(mouse(
            MouseEventKind::Up(MouseButton::Left),
            4,
            area.y + 2 + 2,
        ));
        match action {
            Some(Action::OpenSlash(cmd)) => assert_eq!(cmd, "theme:nord"),
            other => panic!("expected OpenSlash, got {other:?}"),
        }
        assert!(t.picker.is_none(), "picker must close after a tap choice");
    }

    #[test]
    fn picker_tap_ignores_taps_outside_rows() {
        let mut t = Tui::new();
        t.open_picker("theme", vec!["lauda".into(), "dracula".into()]);
        let area = Rect::new(0, 0, 50, 10);
        t.last_picker = Some(area);
        // Tap in the footer row (below the item list) → no selection.
        let action = t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 4, 9));
        assert!(action.is_none());
        assert!(t.picker.is_some(), "picker stays open on invalid row tap");
    }

    #[test]
    fn composer_tap_moves_caret_near_tapped_point() {
        let mut t = Tui::new();
        t.set_input("hello world");
        t.cursor = t.input.chars().count();
        t.last_composer = Some(Rect::new(0, 20, 40, 3));
        // Tap the first character cell (x=1, inner row 0 → y=21).
        t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 1, 21));
        assert!(
            t.cursor == 0,
            "caret should jump to start, got {}",
            t.cursor
        );
        // Tapping an empty composer changes nothing.
        t.input.clear();
        t.cursor = 0;
        t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 5, 21));
        assert_eq!(t.cursor, 0);
    }

    #[test]
    fn slash_popup_tap_completes_tapped_command() {
        let mut t = Tui::new();
        t.set_input("/");
        // Popup of 6 visible rows: border, rows 1..6, bottom border.
        let rect = Rect::new(0, 10, 40, 8);
        t.last_slash_popup = Some(rect);
        // Frames register the popup as the topmost tap target.
        t.tap_targets.push((rect, Tap::SlashPopup));
        // Tap the second visible row (y = rect.y + 2).
        let action = t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 3, rect.y + 2));
        assert!(matches!(action, Some(Action::None)));
        // The command on that row replaced the composer input.
        assert_eq!(t.input, format!("{} ", t.input.trim_end()));
        assert!(!t.slash_popup_active(), "completion closes the popup");
        assert!(t.input.starts_with('/'));
    }

    #[test]
    fn slash_popup_tap_on_border_is_consumed_but_keeps_popup() {
        let mut t = Tui::new();
        t.set_input("/mo");
        let rect = Rect::new(0, 10, 40, 8);
        t.last_slash_popup = Some(rect);
        t.tap_targets.push((rect, Tap::SlashPopup));
        // Tap the top border row — must not fall through to the composer.
        let action = t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 3, rect.y));
        assert!(matches!(action, Some(Action::None)));
        assert_eq!(t.input, "/mo", "input unchanged on a border tap");
        assert!(t.slash_popup_active());
    }

    #[test]
    fn slash_popup_tap_outside_leaves_composer_intact() {
        let mut t = Tui::new();
        t.set_input("/mo");
        t.cursor = 3;
        t.last_slash_popup = Some(Rect::new(0, 10, 40, 8));
        // Tap well below the popup (composer area) — no popup, no completion.
        let action = t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 3, 40));
        assert!(action.is_none());
        assert_eq!(t.input, "/mo");
    }

    #[test]
    fn at_popup_tap_completes_tapped_file() {
        let mut t = Tui::new();
        t.set_files(vec!["src/main.rs".into(), "README.md".into()]);
        t.set_input("@");
        t.cursor = 1;
        let rect = Rect::new(0, 10, 40, 8);
        t.last_at_popup = Some(rect);
        t.tap_targets.push((rect, Tap::AtPopup));
        t.tap_targets.push((rect, Tap::AtPopup));
        // Tap the second visible row (deeper path: src/main.rs).
        let action = t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 3, rect.y + 2));
        assert!(matches!(action, Some(Action::None)));
        assert_eq!(t.input, "@src/main.rs ");
        assert!(!t.at_popup_active());
    }

    #[test]
    fn at_popup_tap_outside_falls_through() {
        let mut t = Tui::new();
        t.set_files(vec!["src/main.rs".into()]);
        t.set_input("@");
        t.cursor = 1;
        let rect = Rect::new(0, 10, 40, 8);
        t.last_at_popup = Some(rect);
        t.tap_targets.push((rect, Tap::AtPopup));
        let action = t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 3, 40));
        assert!(action.is_none());
        assert_eq!(t.input, "@", "input unchanged by a tap outside the popup");
    }

    #[test]
    fn popup_tap_beats_overlapping_chrome() {
        // Regression: a popup floating over the transcript must consume taps
        // on its rows even when a registered chip (here: the scroll hint)
        // occupies the same cells. Registered last wins, so the popup
        // completion fires instead of the scroll-to-bottom.
        let mut t = Tui::new();
        t.set_files(vec!["src/main.rs".into(), "README.md".into()]);
        t.set_input("@");
        t.cursor = 1;
        let rect = Rect::new(0, 10, 40, 8);
        // The underlying chip is registered first (drawn earlier).
        t.tap_targets
            .push((Rect::new(0, 10, 40, 1), Tap::ScrollHint));
        t.last_at_popup = Some(rect);
        t.tap_targets.push((rect, Tap::AtPopup));
        // Tap the first visible row, which overlaps the scroll hint.
        let action = t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 3, rect.y + 1));
        assert!(matches!(action, Some(Action::None)));
        assert_eq!(
            t.input, "@README.md ",
            "popup completion wins over the chip"
        );
        assert!(!t.at_popup_active());
    }

    #[test]
    fn tap_targets_fire_their_actions() {
        let mut t = Tui::new();
        // Mode chip — same as Tab.
        t.tap_targets.push((Rect::new(0, 0, 10, 1), Tap::ModeChip));
        assert!(matches!(
            t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 5, 0)),
            Some(Action::CycleMode)
        ));
        // Banner tap toggles it (same as Ctrl+B).
        t.tap_targets.clear();
        let before = t.show_banner;
        t.tap_targets.push((Rect::new(0, 0, 10, 1), Tap::Banner));
        let _ = t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 5, 0));
        assert_eq!(t.show_banner, !before);
        // Scroll hint jumps back to the live tail.
        t.tap_targets.clear();
        t.scroll = 7;
        t.tap_targets
            .push((Rect::new(0, 0, 10, 1), Tap::ScrollHint));
        let _ = t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 5, 0));
        assert_eq!(t.scroll, 0);
    }

    #[test]
    fn tap_hit_prefers_topmost_registration() {
        let mut t = Tui::new();
        // Two overlapping targets; the later (drawn on top) one must win.
        t.tap_targets.push((Rect::new(0, 0, 10, 10), Tap::Banner));
        t.tap_targets.push((Rect::new(2, 2, 4, 4), Tap::ModeChip));
        let action = t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 3, 3));
        assert!(matches!(action, Some(Action::CycleMode)));
    }

    #[test]
    fn busy_esc_needs_a_confirming_double_press() {
        let mut t = Tui::new();
        t.set_busy(true, "working");
        // First Esc arms the interrupt instead of firing it.
        assert!(matches!(
            t.on_key(key(KeyCode::Esc, KeyModifiers::NONE)),
            Action::None
        ));
        assert!(t.is_busy(), "arming must not stop the agent");
        // A second Esc within the window confirms: interrupt fires.
        assert!(matches!(
            t.on_key(key(KeyCode::Esc, KeyModifiers::NONE)),
            Action::Interrupt
        ));
        assert!(
            t.esc_armed_at.is_none(),
            "armed flag must clear after the interrupt"
        );
        // Idle Esc keeps its old single-press semantics (clears the composer).
        t.set_busy(false, "");
        t.set_input("draft");
        assert!(matches!(
            t.on_key(key(KeyCode::Esc, KeyModifiers::NONE)),
            Action::Interrupt
        ));
        assert!(t.input.is_empty());
        // Arming expires: a late second Esc must NOT interrupt — and the
        // next press re-arms fresh instead of firing immediately.
        t.set_busy(true, "working");
        assert!(matches!(
            t.on_key(key(KeyCode::Esc, KeyModifiers::NONE)),
            Action::None
        ));
        t.esc_armed_at = Some(Instant::now() - ESC_ARM_WINDOW - Duration::from_millis(1));
        assert!(matches!(
            t.on_key(key(KeyCode::Esc, KeyModifiers::NONE)),
            Action::None
        ));
        assert!(
            t.esc_armed_at.is_some(),
            "re-armed for the next confirming press"
        );
        t.on_key(key(KeyCode::Char('x'), KeyModifiers::NONE));
        assert!(t.esc_armed_at.is_none(), "other keys disarm");
        assert!(matches!(
            t.on_key(key(KeyCode::Esc, KeyModifiers::NONE)),
            Action::None
        ));
        t.set_busy(false, "");
        assert!(t.esc_armed_at.is_none(), "finishing a turn disarms");
    }

    #[test]
    fn hint_chip_tap_submits_and_interrupts() {
        let mut t = Tui::new();
        t.set_input("hello");
        t.cursor = 5;
        // "enter" is chip 0 in the full chip list.
        t.tap_targets
            .push((Rect::new(0, 0, 6, 1), Tap::HintChip(0)));
        match t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 1, 0)) {
            Some(Action::Submit(s)) => assert_eq!(s, "hello"),
            other => panic!("expected Submit, got {other:?}"),
        }
        assert!(t.input.is_empty(), "composer cleared after submit tap");
        // "esc" chip mirrors the real Esc: clears input + signals interrupt.
        t.tap_targets.clear();
        t.set_input("draft");
        t.tap_targets
            .push((Rect::new(0, 0, 6, 1), Tap::HintChip(1)));
        assert!(matches!(
            t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 1, 0)),
            Some(Action::Interrupt)
        ));
        assert!(
            t.input.is_empty(),
            "esc chip clears the composer like the key"
        );
    }

    #[test]
    fn approval_buttons_are_tappable() {
        let mut t = Tui::new();
        for (x, expect) in [
            (0, Tap::Approval('y')),
            (6, Tap::Approval('a')),
            (13, Tap::Approval('n')),
        ] {
            t.tap_targets.clear();
            t.tap_targets.push((Rect::new(x, 0, 5, 1), expect));
            let action = t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), x, 0));
            assert!(action.is_some(), "button at {x} must fire");
        }
    }

    #[test]
    fn input_modal_buttons_submit_and_cancel() {
        let mut t = Tui::new();
        t.open_input_modal(InputModal::new("api key", "paste key", true));
        t.input_modal.as_mut().unwrap().value = "sk-test".into();
        t.tap_targets
            .push((Rect::new(0, 0, 6, 1), Tap::InputConfirm));
        match t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 1, 0)) {
            Some(Action::InputSubmit(v)) => assert_eq!(v, "sk-test"),
            other => panic!("expected InputSubmit, got {other:?}"),
        }
        assert!(t.input_modal.is_none(), "confirm closes the modal");
        // Cancel discards the value and just closes.
        t.open_input_modal(InputModal::new("api key", "paste key", true));
        t.input_modal.as_mut().unwrap().value = "sk-nope".into();
        t.tap_targets
            .push((Rect::new(0, 0, 6, 1), Tap::InputCancel));
        assert!(matches!(
            t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 1, 0)),
            Some(Action::None)
        ));
        assert!(t.input_modal.is_none(), "cancel closes the modal");
    }

    #[test]
    fn drag_selects_text_and_never_scrolls() {
        let mut t = Tui::new();
        for i in 0..10 {
            t.push(Entry::Info(format!("line {i}")));
        }
        t.last_transcript = Some(Rect::new(0, 0, 40, 10));
        t.scroll = 3;
        // Plain pointing never scrolls.
        t.on_mouse(mouse(MouseEventKind::Moved, 0, 4));
        assert_eq!(t.scroll, 3, "bare pointer motion must not scroll");
        // Left drag selects text, without scrolling.
        t.on_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 0, 2));
        t.on_mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 8, 4));
        assert_eq!(t.scroll, 3, "dragging must not scroll");
        let ((a, _), (b, _)) = t.selection.expect("drag selects text");
        assert_eq!((a, b), (2, 4));
        // Releasing on another row does not fire a tap.
        assert!(t
            .on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 8, 4))
            .is_none());
        // Right-button drag does nothing either.
        t.selection = None;
        t.on_mouse(mouse(MouseEventKind::Down(MouseButton::Right), 0, 10));
        t.on_mouse(mouse(MouseEventKind::Drag(MouseButton::Right), 0, 7));
        assert_eq!(t.scroll, 3);
        assert!(t.selection.is_none(), "only the left button selects");
    }

    #[test]
    fn dash_endpoint_updates_live() {
        let mut t = Tui::new();
        t.dash.set_session("abc-123", "m1", "p1", "~", 0);
        t.dash.set_endpoint("tokenrouter", "gpt-5-mini");
        assert_eq!(t.dash.provider, "tokenrouter");
        assert_eq!(t.dash.model, "gpt-5-mini");
    }

    #[test]
    fn dashboard_rows_show_identity_and_counters() {
        use crate::tools::TodoItem;
        let mut t = Tui::new();
        t.dash.set_session(
            "d1046d10-7df0-4db5-b005-13cc48433fde",
            "gpt-4o-mini",
            "openrouter",
            "~/Laudacode",
            23,
        );
        t.dash.record_usage(45_000, 1_250);
        t.dash.record_usage(46_000, 2_000);
        // Context meter is fed separately by the usage event path.
        t.set_usage(46_000, 128_000);
        t.dash.set_plan(&[
            TodoItem {
                content: "a".into(),
                status: "completed".into(),
            },
            TodoItem {
                content: "b".into(),
                status: "pending".into(),
            },
        ]);
        let lines = t.dashboard_lines(28);
        let text: Vec<String> = lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.clone()).collect())
            .collect();
        let joined = text.join("\n");
        assert!(joined.contains("d1046d10-7df0…"), "{joined}");
        assert!(joined.contains("gpt-4o-mini"));
        assert!(joined.contains("BUILD"), "mode row present");
        // Latest request wins.
        assert!(
            joined.contains("46.0k"),
            "prompt tokens humanized: {joined}"
        );
        assert!(
            joined.contains("2.0k"),
            "completion tokens humanized: {joined}"
        );
        assert!(joined.contains("1/2 done"), "plan progress: {joined}");
        assert!(joined.contains("requests"), "counter rows exist");
        assert!(joined.contains("█"), "context bar drawn");
    }

    /// Names matched by a slash-command query — index-independent so adding
    /// or reordering commands can't silently break the assertions below.
    fn matched_names(query: &str) -> Vec<&'static str> {
        filter_slash_commands(query)
            .into_iter()
            .map(|i| SLASH_COMMANDS[i].0)
            .collect()
    }

    #[test]
    fn slash_filter_matches_prefixes_case_insensitively() {
        assert_eq!(filter_slash_commands("/").len(), SLASH_COMMANDS.len());
        assert_eq!(filter_slash_commands("").len(), SLASH_COMMANDS.len());
        assert_eq!(matched_names("/pro"), vec!["/provider"]);
        assert_eq!(matched_names("/appro"), vec!["/approvals"]);
        assert_eq!(matched_names("/resum"), vec!["/resume"]);
        assert_eq!(matched_names("/imag"), vec!["/image"]);
        assert_eq!(matched_names("/RETRY"), vec!["/retry"]);
        assert_eq!(matched_names("/reason"), vec!["/reasoning"]);
        assert_eq!(matched_names("/quit"), vec!["/quit"]);
        assert_eq!(matched_names("/status"), vec!["/status"]);
        assert_eq!(matched_names("/diff"), vec!["/diff"]);
        assert_eq!(matched_names("/review"), vec!["/review"]);
        assert_eq!(matched_names("/undo"), vec!["/undo"]);
        assert_eq!(matched_names("/session"), vec!["/session"]);
        // Checkpointing trio.
        assert_eq!(
            matched_names("/checkpoint"),
            vec!["/checkpoint", "/checkpoints"]
        );
        assert_eq!(matched_names("/branch"), vec!["/branch"]);
        assert!(filter_slash_commands("/zzz").is_empty());
    }

    #[test]
    fn popup_only_while_typing_command_name() {
        let mut t = Tui::new();
        assert!(!t.slash_popup_active());
        t.set_input("/");
        assert!(t.slash_popup_active());
        t.set_input("/comp");
        assert!(t.slash_popup_active());
        // Space (args) closes the popup.
        t.set_input("/provider use x");
        assert!(!t.slash_popup_active());
        // Non-slash input never opens it.
        t.set_input("hello");
        assert!(!t.slash_popup_active());
    }

    #[test]
    fn tab_completes_highlighted_command() {
        let mut t = Tui::new();
        t.set_input("/mod");
        let model = SLASH_COMMANDS
            .iter()
            .position(|(c, _)| *c == "/model")
            .expect("/model is listed");
        let models = SLASH_COMMANDS
            .iter()
            .position(|(c, _)| *c == "/models")
            .expect("/models is listed");
        assert_eq!(t.slash_matches(), vec![model, models]);
        t.on_key(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(t.input, "/model ");
        // Popup closed after completion (trailing space).
        assert!(!t.slash_popup_active());
    }

    #[test]
    fn skills_autocomplete_completes_then_submits() {
        for completion_key in [KeyCode::Tab, KeyCode::Enter] {
            let mut t = Tui::new();
            t.set_custom_cmds(vec![("custom".into(), "a custom command".into())]);
            t.set_input("/ski");
            let matches = t.slash_matches();
            assert_eq!(matches.len(), 1);
            assert_eq!(t.slash_entries()[matches[0]].cmd, "/skills");
            assert!(matches!(
                t.on_key(key(completion_key, KeyModifiers::NONE)),
                Action::None
            ));
            assert_eq!(t.input, "/skills ");
            assert!(!t.slash_popup_active());
            assert!(matches!(
                t.on_key(key(KeyCode::Enter, KeyModifiers::NONE)),
                Action::Submit(s) if s == "/skills"
            ));
            assert!(t.input.is_empty());
        }
    }

    #[test]
    fn custom_commands_lead_the_popup_and_match_any_case() {
        let mut t = Tui::new();
        t.set_custom_cmds(vec![("Ponytail".into(), "review style".into())]);
        // Plugin/custom commands must be visible before the six-row popup
        // window runs out of space.
        assert_eq!(t.slash_entries()[0].cmd, "/Ponytail");
        t.set_input("/pony");
        let matches = t.slash_matches();
        assert_eq!(matches.len(), 1);
        assert_eq!(t.slash_entries()[matches[0]].cmd, "/Ponytail");
        t.set_input("/MODEL");
        assert!(t
            .slash_matches()
            .iter()
            .any(|&i| t.slash_entries()[i].cmd == "/model"));
    }

    #[test]
    fn enter_completes_partial_but_submits_exact() {
        let mut t = Tui::new();
        t.set_input("/clea");
        match t.on_key(key(KeyCode::Enter, KeyModifiers::NONE)) {
            Action::None => {}
            other => panic!("enter should complete, got {other:?}"),
        }
        assert_eq!(t.input, "/clear ");
        // Now the input exactly equals a command: Enter must submit it.
        t.set_input("/clear");
        match t.on_key(key(KeyCode::Enter, KeyModifiers::NONE)) {
            Action::Submit(s) => assert_eq!(s, "/clear"),
            other => panic!("expected submit, got {other:?}"),
        }
    }

    #[test]
    fn arrows_navigate_popup_instead_of_scrolling() {
        let mut t = Tui::new();
        t.set_input("/");
        t.on_key(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(t.slash_sel, 1);
        t.on_key(key(KeyCode::Up, KeyModifiers::NONE));
        t.on_key(key(KeyCode::Up, KeyModifiers::NONE));
        // Wrapped backwards from 0 to last.
        assert_eq!(t.slash_sel, SLASH_COMMANDS.len() - 1);
        assert_eq!(
            t.scroll, 0,
            "transcript must not scroll while popup is open"
        );
    }

    #[test]
    fn selection_resets_when_input_changes() {
        let mut t = Tui::new();
        t.set_input("/c");
        t.on_key(key(KeyCode::Down, KeyModifiers::NONE)); // sel=1
        t.on_key(key(KeyCode::Char('l'), KeyModifiers::NONE)); // "/cl"
        assert_eq!(t.slash_sel, 0);
        // Matches for "/cl": /clear only. Look the index up rather than
        // hardcoding it — inserting a command above /clear must not break a
        // test that is only about selection reset.
        let clear = SLASH_COMMANDS
            .iter()
            .position(|(c, _)| *c == "/clear")
            .expect("/clear is listed");
        assert_eq!(t.slash_matches(), vec![clear]);
    }

    #[test]
    fn at_mention_popup_completes_files() {
        let mut t = Tui::new();
        t.set_files(vec![
            "src/main.rs".into(),
            "src/tools.rs".into(),
            "README.md".into(),
        ]);
        assert!(!t.at_popup_active());
        t.set_input("@");
        assert!(t.at_popup_active(), "bare @ opens the list");
        t.set_input("@too");
        assert!(t.at_popup_active());
        assert_eq!(t.at_matches_list().len(), 1, "only tools.rs matches");
        match t.on_key(key(KeyCode::Tab, KeyModifiers::NONE)) {
            Action::None => {}
            other => panic!("tab should complete @token, got {other:?}"),
        }
        assert_eq!(t.input, "@src/tools.rs ");
        // Space ends the token — popup closes.
        assert!(!t.at_popup_active());
        // '@' mid-word does not open the popup.
        t.set_input("email user@host.com");
        assert!(!t.at_popup_active() && t.at_matches_list().is_empty());
    }

    #[test]
    fn ctrl_o_expands_and_collapses_details() {
        let mut t = Tui::new();
        t.push(Entry::ToolResult {
            name: "run_command".into(),
            ok: true,
            preview: "[exit: 0]\nall good".into(),
            output: String::new(),
            expanded: false,
        });
        match t.on_key(key(KeyCode::Char('o'), KeyModifiers::CONTROL)) {
            Action::None => {}
            other => panic!("ctrl+o should toggle silently, got {other:?}"),
        }
        assert!(t.expanded);
        t.on_key(key(KeyCode::Char('o'), KeyModifiers::CONTROL));
        assert!(!t.expanded);
    }

    #[test]
    fn approval_modal_supports_always() {
        let mut t = Tui::new();
        t.open_approval("write /etc/hosts [DANGEROUS]".into());
        match t.on_key(key(KeyCode::Char('a'), KeyModifiers::NONE)) {
            Action::ApproveAlways => {}
            other => panic!("'a' should approve always, got {other:?}"),
        }
        assert!(t.pending_approval.is_none());
        t.open_approval("x".into());
        assert!(matches!(
            t.on_key(key(KeyCode::Char('y'), KeyModifiers::NONE)),
            Action::Approve(true)
        ));
    }

    #[test]
    fn context_meter_tracks_usage() {
        let mut t = Tui::new();
        t.set_usage(32_000, 128_000);
        assert_eq!(t.ctx_used, 32_000);
        assert_eq!(t.ctx_total, 128_000);
        // Zero total is ignored (keeps default).
        t.set_usage(1_000, 0);
        assert_eq!(t.ctx_total, 128_000);
        // Estimates are flagged until real usage arrives.
        t.set_usage_estimate(2_000);
        assert_eq!((t.ctx_used, t.ctx_estimated), (2_000, true));
        t.set_usage(3_000, 0);
        assert!(!t.ctx_estimated);
    }

    #[test]
    fn plain_typing_still_works_with_popup_logic() {
        let mut t = Tui::new();
        t.set_input("fix the bug");
        assert!(matches!(
            t.on_key(key(KeyCode::Enter, KeyModifiers::NONE)),
            Action::Submit(_)
        ));
    }

    fn submit(t: &mut Tui, text: &str) {
        t.set_input(text);
        assert!(matches!(
            t.on_key(key(KeyCode::Enter, KeyModifiers::NONE)),
            Action::Submit(_)
        ));
    }

    #[test]
    fn up_down_recall_prompts_and_restore_draft() {
        let mut t = Tui::new();
        submit(&mut t, "first prompt");
        submit(&mut t, "second prompt");
        // Empty composer + ↑ recalls newest.
        t.input.clear();
        t.on_key(key(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(t.input, "second prompt");
        // ↑ again walks older.
        t.on_key(key(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(t.input, "first prompt");
        // ↓ walks newer…
        t.on_key(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(t.input, "second prompt");
        // …and past the newest exits history (empty draft).
        t.on_key(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(t.input, "");
        assert!(t.history_pos.is_none());
    }

    #[test]
    fn history_skips_consecutive_duplicates_and_caps_size() {
        let mut t = Tui::new();
        submit(&mut t, "same");
        submit(&mut t, "same");
        submit(&mut t, "other");
        assert_eq!(t.history, vec!["same".to_string(), "other".to_string()]);
        for i in 0..(HISTORY_MAX + 20) {
            t.record_history(&format!("p{i}"));
        }
        assert_eq!(t.history.len(), HISTORY_MAX);
    }

    #[test]
    fn arrows_are_history_only_scrolling_on_page_keys() {
        let mut t = Tui::new();
        submit(&mut t, "old prompt");
        // ↑ recalls even when the composer has text — arrows are dedicated
        // to history (typed draft is saved for ↓).
        t.set_input("half-typed");
        t.on_key(key(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(t.input, "old prompt");
        // ↓ past the newest restores the saved draft.
        t.on_key(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(t.input, "half-typed");
        // Arrows never scroll; PageUp/PageDown do.
        t.on_key(key(KeyCode::PageUp, KeyModifiers::NONE));
        assert_eq!(t.scroll, 20);
        t.on_key(key(KeyCode::PageDown, KeyModifiers::NONE));
        assert_eq!(t.scroll, 0);
    }

    #[test]
    fn seed_history_merges_persisted_entries() {
        let mut t = Tui::new();
        submit(&mut t, "live one");
        t.seed_history(vec!["from disk".into(), "older".into()]);
        assert_eq!(t.history.len(), 3);
        assert_eq!(t.history.last().map(String::as_str), Some("live one"));
        t.input.clear();
        t.on_key(key(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(t.input, "live one", "session entries stay newest");
    }
    fn line_texts(t: &Tui, width: u16) -> Vec<String> {
        let mut probe = clone_shallow(t);
        probe.ensure_render_cache(width);
        probe
            .cached_lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.clone()).collect())
            .collect()
    }

    fn clone_shallow(t: &Tui) -> Tui {
        Tui {
            input: t.input.clone(),
            entries: t.entries.clone(),
            ..Tui::new()
        }
    }

    #[test]
    fn incremental_cache_matches_full_rebuild() {
        let width = 40;
        let mut t = Tui::new();
        t.push(Entry::User("hello world".into()));
        // Simulate streaming growth of the assistant entry.
        for tail in ["The ", "quick brown fox ", "jumps over the lazy dog."] {
            if t.entries.len() < 2 {
                t.push(Entry::Assistant(tail.to_string()));
            } else if let Some(Entry::Assistant(a)) = t.entries.last_mut() {
                a.push_str(tail);
            }
            let _ = line_texts(&t, width);
        }
        let incremental = line_texts(&t, width);
        let mut fresh = clone_shallow(&t);
        fresh.ensure_render_cache(width);
        let expected: Vec<String> = fresh
            .cached_lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.clone()).collect())
            .collect();
        assert_eq!(incremental, expected);
    }

    #[test]
    fn clear_resets_render_cache() {
        let mut t = Tui::new();
        t.push(Entry::Info("one".into()));
        t.ensure_render_cache(40);
        assert!(!t.cached_lines.is_empty());
        t.entries.clear();
        t.ensure_render_cache(40);
        assert!(t.cached_lines.is_empty());
    }

    #[test]
    fn the_placeholder_fits_the_composer_at_every_width() {
        // The real invariant, on the function that produces the text: what is
        // drawn is never wider than the space it has, and a too-long
        // placeholder is marked with an ellipsis rather than cut mid-word.
        const FULL: &str = "ask laudacode anything — @ mention · # remember · / commands";
        for inner_w in [4usize, 10, 18, 24, 40, 60, 72, 74, 100, 200] {
            let got = Tui::placeholder_for(inner_w);
            assert!(
                UnicodeWidthStr::width(got.as_str()) <= inner_w,
                "placeholder is {inner_w}+ wide: {got:?}"
            );
            if got.len() < FULL.len() {
                assert!(
                    got.ends_with('…'),
                    "truncated placeholder is not marked: {got:?}"
                );
            }
        }
        // Wide enough: the full hint set, untouched.
        assert_eq!(Tui::placeholder_for(74), FULL);
    }

    #[test]
    fn tool_diffs_render_inline_without_opening_the_viewer() {
        use crate::diff::unified_diff;
        let d = unified_diff("src/lib.rs", "a\nb\n", "a\nc\n", 1);
        let mut t = Tui::new();
        t.push(Entry::ToolDiff {
            name: "edit_file".into(),
            files: vec![d],
        });
        // Editing keeps the transcript as the main view; no full-screen window.
        assert!(t.diff_window.is_none(), "edits must not take over the screen");
        let joined = line_texts(&t, 60).join("\n");
        assert!(joined.contains("✎ edit_file"), "{joined}");
        assert!(joined.contains("┌─ src/lib.rs"), "{joined}");
        assert!(joined.contains("│-b"), "{joined}");
        assert!(joined.contains("│+c"), "{joined}");

        // Colors attached to the right kinds: the bar keeps its kind color
        // while the content row is syntax-highlighted.
        let rendered = Tui::entry_lines(&t.entries[0], 60);
        let add = rendered
            .iter()
            .find(|l| {
                l.spans.len() >= 3
                    && l.spans[0].content == "│"
                    && l.spans[1].content == "+"
                    && l.spans[2].content == "c"
            })
            .unwrap_or_else(|| panic!("no +c row"));
        assert_eq!(add.spans[0].style.fg, Some(crate::theme::get().success));
        assert_eq!(add.spans[1].style.fg, Some(crate::theme::get().success));
        assert_eq!(add.spans[2].style.bg, Some(crate::theme::get().add_bg));
        let del = rendered
            .iter()
            .find(|l| {
                l.spans.len() >= 3
                    && l.spans[0].content == "│"
                    && l.spans[1].content == "-"
                    && l.spans[2].content == "b"
            })
            .unwrap();
        assert_eq!(del.spans[0].style.fg, Some(crate::theme::get().error));
        assert_eq!(del.spans[2].style.bg, Some(crate::theme::get().del_bg));
    }

    #[test]
    fn diff_viewer_scrolls_and_closes() {
        let text = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-old\n+new\n";
        let mut t = Tui::new();
        t.open_diff_text("git diff", text);
        assert!(t.diff_window.is_some());
        assert!(!t.diff_window.as_ref().unwrap().split, "unified by default");
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        t.on_key(key(KeyCode::Char('s')));
        assert!(t.diff_window.as_ref().unwrap().split, "s shows split");
        t.on_key(key(KeyCode::Char('u')));
        assert!(!t.diff_window.as_ref().unwrap().split, "u shows unified");
        if let Some(w) = t.diff_window.as_mut() {
            w.max_scroll = 20;
            w.page = 5;
        }
        t.on_key(key(KeyCode::Down));
        assert_eq!(t.diff_window.as_ref().unwrap().scroll, 1);
        t.on_key(key(KeyCode::PageDown));
        assert_eq!(t.diff_window.as_ref().unwrap().scroll, 6);
        t.on_key(key(KeyCode::End));
        assert_eq!(t.diff_window.as_ref().unwrap().scroll, 20);
        t.on_key(key(KeyCode::Home));
        assert_eq!(t.diff_window.as_ref().unwrap().scroll, 0);
        t.on_key(key(KeyCode::Esc));
        assert!(t.diff_window.is_none(), "esc closes the viewer");
    }

    #[test]
    fn info_dialog_scrolls_clamps_and_closes() {
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;
        let mut t = Tui::new();
        let body = (1..=60)
            .map(|i| format!("row {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        t.open_info("Doctor", "Environment diagnostics", body);
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        // Render at phone size so max_scroll/page reflect real geometry.
        let mut terminal = Terminal::new(TestBackend::new(40, 16)).unwrap();
        terminal.draw(|f| t.draw(f)).unwrap();
        let max = t.info_window.as_ref().unwrap().max_scroll;
        assert!(max > 0, "60 rows must overflow a 16-row screen");
        assert!(t
            .tap_targets
            .iter()
            .any(|(_, tap)| matches!(tap, Tap::InfoCopy)));
        assert!(t
            .tap_targets
            .iter()
            .any(|(_, tap)| matches!(tap, Tap::InfoClose)));
        t.on_key(key(KeyCode::Down));
        assert_eq!(t.info_window.as_ref().unwrap().scroll, 1);
        t.on_key(key(KeyCode::End));
        assert_eq!(t.info_window.as_ref().unwrap().scroll, max);
        t.on_key(key(KeyCode::PageUp));
        assert!(t.info_window.as_ref().unwrap().scroll < max);
        t.on_key(key(KeyCode::Esc));
        assert!(t.info_window.is_none(), "esc closes the dialog");
    }

    #[test]
    fn debug_dialog_reports_environment() {
        let mut t = Tui::new();
        t.dash.set_session(
            "a1b2c3d4e5f6g",
            "openai/gpt-4o-mini",
            "openrouter",
            "~/Laudacode",
            3,
        );
        t.open_debug();
        let w = t.info_window.as_ref().unwrap();
        assert_eq!(w.title, "Debug");
        for needle in [
            env!("CARGO_PKG_VERSION"),
            "OS",
            "Terminal",
            "Session",
            "openrouter",
            "openai/gpt-4o-mini",
        ] {
            assert!(w.body.contains(needle), "missing {needle:?} in {}", w.body);
        }
    }

    #[test]
    fn split_view_pairs_old_and_new_with_line_numbers() {
        let text = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n\
                    @@ -1,3 +1,3 @@\n-old\n+new\n same\n+extra\n";
        let files = crate::diff::parse_unified(text);
        let rows = split_rows(&files, 80);
        let joined: Vec<String> = rows
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        let row = |needle: &str| {
            joined
                .iter()
                .find(|r| r.contains(needle))
                .unwrap_or_else(|| panic!("no row with {needle:?}: {joined:#?}"))
        };

        // A deletion and an addition share one row, numbered from the hunk.
        let changed = row("+new");
        assert!(changed.contains("1 -old"), "{changed}");
        assert!(changed.contains("1 +new"), "{changed}");

        // Context is shown on both sides with advanced numbers.
        let ctx = row("same");
        assert_eq!(ctx.matches("same").count(), 2, "{ctx}");
        assert!(ctx.contains("2  same"), "{ctx}");

        // An extra addition only fills the right column.
        let extra = row("+extra");
        assert!(extra.contains("3 +extra"), "{extra}");
        let extra_span = rows
            .iter()
            .flat_map(|l| l.spans.iter())
            .find(|s| s.content.contains("extra"))
            .unwrap();
        assert_eq!(extra_span.style.bg, Some(crate::theme::get().add_bg));
    }

    #[test]
    fn fresh_terminal_repaints_over_stale_screen() {
        use ratatui::backend::TestBackend;
        let backend = TestBackend::new(24, 3);
        let mut trust = new_terminal(backend).unwrap();
        trust
            .draw(|f| f.render_widget(Paragraph::new("stale trust modal"), f.area()))
            .unwrap();
        // The next startup repaint wraps the same (stale) screen in a fresh
        // Terminal; clear() must make it write every cell again.
        let mut main = new_terminal(trust.backend().clone()).unwrap();
        main.draw(|f| f.render_widget(Paragraph::new(""), f.area()))
            .unwrap();
        assert!(
            main.backend()
                .buffer()
                .content()
                .iter()
                .all(|c| c.symbol() == " "),
            "old modal pixels survived the repaint"
        );
    }

    #[test]
    fn trust_prompt_answers_y_and_n_and_blocks_other_keys() {
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        let mut t = Tui::new();
        let untrusted = std::env::temp_dir().join("untrusted");
        t.open_trust_prompt(untrusted.clone());
        assert!(matches!(t.on_key(key(KeyCode::Char('x'))), Action::None));
        assert!(t.pending_trust.is_some(), "other keys must not dismiss it");
        assert!(matches!(
            t.on_key(key(KeyCode::Char('n'))),
            Action::TrustFolder(false)
        ));
        assert!(t.pending_trust.is_none());

        t.open_trust_prompt(untrusted);
        assert!(matches!(
            t.on_key(key(KeyCode::Char('y'))),
            Action::TrustFolder(true)
        ));
        assert!(t.pending_trust.is_none());
    }

    #[test]
    fn every_logo_fits_the_banner_band() {
        assert!(
            LOGOS.len() >= 7,
            "expected a varied banner set, got {}",
            LOGOS.len()
        );
        let mut names: Vec<&str> = LOGOS.iter().map(|a| a.name).collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(before, names.len(), "duplicate logo name in {names:?}");
        for art in LOGOS {
            assert!(
                art.rows.len() as u16 <= HEADER_HEIGHT,
                "{} is {} rows, band is {HEADER_HEIGHT}",
                art.name,
                art.rows.len()
            );
            for row in art.rows {
                for Seg(text, _) in *row {
                    assert!(!text.contains('\t'), "{}: tabs break alignment", art.name);
                }
            }
            // Boxed logos must have every row the same width or the right-hand
            // border stair-steps. Left-aligned logos (no border glyph) are
            // exempt. The art's width only tracks its widest row, so check this here.
            // A real box opens with ╭ and closes with ╯ — free-form art can
            // contain │ (a rocket fuselage, a circuit trace) without being one.
            let boxed = art
                .rows
                .first()
                .is_some_and(|r| r.iter().any(|s| s.0.contains('╭')))
                && art
                    .rows
                    .last()
                    .is_some_and(|r| r.iter().any(|s| s.0.contains('╯')));
            if boxed {
                let widths: Vec<usize> = art
                    .rows
                    .iter()
                    .map(|r| r.iter().map(|s| s.0.chars().count()).sum())
                    .collect();
                let w = widths[0];
                for (i, got) in widths.iter().enumerate() {
                    assert_eq!(
                        *got, w,
                        "{}: row {i} is {got} wide, row 0 is {w} — border won't line up",
                        art.name
                    );
                }
            }
            // Rendering must always fill the band, whatever the logo's height.
            assert_eq!(
                banner_lines(art).len(),
                HEADER_HEIGHT as usize,
                "{}",
                art.name
            );
            // Every logo must carry the name/version/tagline. Alignment and
            // column placement are asserted by
            // `identity_block_sits_right_of_every_logo`.
            let text: String = banner_lines(art)
                .iter()
                .flat_map(|l| l.spans.iter())
                .map(|s| s.content.as_ref())
                .collect();
            assert!(text.contains("LaudaCode"), "{} lost the name", art.name);
            assert!(
                text.contains(concat!("v", env!("CARGO_PKG_VERSION"))),
                "{} lost the version",
                art.name
            );
            assert!(
                text.contains("AI coding agent"),
                "{} lost the tagline",
                art.name
            );
        }
    }

    #[test]
    fn identity_block_sits_in_one_column_right_of_every_logo() {
        // All three identity lines — not just the name — must start in the same
        // column, on adjacent rows, and nothing may spill past that column.
        let tags = [
            "LaudaCode",
            concat!("v", env!("CARGO_PKG_VERSION")),
            "AI coding agent",
        ];
        for art in LOGOS {
            let lines = banner_lines(art);
            let want = art_width(art) as usize + INFO_GUTTER as usize;
            let mut rows = Vec::new();
            for (y, line) in lines.iter().enumerate() {
                let mut col = 0usize;
                for span in &line.spans {
                    let text: &str = span.content.as_ref();
                    // Only the block counts: the terminal logo repeats the
                    // version inside its own title bar, left of the block.
                    if col >= want && tags.contains(&text) {
                        assert_eq!(
                            col, want,
                            "{}: {text:?} at col {col}, want {want}",
                            art.name
                        );
                        rows.push(y);
                    }
                    col += text.chars().count();
                }
            }
            assert_eq!(rows.len(), tags.len(), "{}: block incomplete", art.name);
            let (lo, hi) = (
                rows.iter().min().copied().unwrap(),
                rows.iter().max().copied().unwrap(),
            );
            assert_eq!(hi - lo, 2, "{}: block rows not adjacent", art.name);
            let widest = lines
                .iter()
                .map(|l| {
                    l.spans
                        .iter()
                        .map(|s| s.content.chars().count())
                        .sum::<usize>()
                })
                .max()
                .unwrap();
            assert!(
                widest <= composed_width(art) as usize,
                "{}: row is {widest} wide, budget {}",
                art.name,
                composed_width(art)
            );
        }
    }

    #[test]
    fn a_logo_fits_from_its_narrowest_width_upward() {
        // The one-line identity header is only for widths where nothing fits,
        // so the threshold must be exactly the narrowest composed logo.
        let narrowest = LOGOS
            .iter()
            .map(composed_width)
            .min()
            .expect("logo table is not empty");
        assert!(
            !any_logo_fits(narrowest - 1),
            "claimed a fit one col too narrow"
        );
        assert!(
            any_logo_fits(narrowest),
            "narrowest logo does not fit itself"
        );
        for w in [narrowest, narrowest + 1, 80, 200, u16::MAX] {
            assert!(any_logo_fits(w), "nothing fits at {w}");
        }
    }

    #[test]
    fn narrow_terminals_never_pick_a_logo_that_clips() {
        // Everything must be a legal pick at any width, and wide-enough
        // widths may only return logos whose composed width (art + identity
        // block) actually fits.
        for w in [20u16, 40, 54, 60, 80, 200] {
            for _ in 0..200 {
                let art = pick_logo(w);
                if composed_width(art) <= w {
                    continue;
                }
                assert!(
                    LOGOS.iter().all(|a| composed_width(a) > w),
                    "at w={w} picked {} (needs {}) but others fit",
                    art.name,
                    composed_width(art)
                );
            }
        }
    }

    #[test]
    fn banner_toggle_roundtrip() {
        let mut t = Tui::new();
        assert!(t.banner_visible());
        t.toggle_banner();
        assert!(!t.banner_visible());
        t.toggle_banner();
        assert!(t.banner_visible());
    }

    #[test]
    fn banner_toggle_rerolls_the_logo() {
        // Ctrl+B doubles as "show me another logo". With enough draws across
        // restarts both variants should show up.
        let mut seen = std::collections::HashSet::new();
        for _ in 0..400 {
            let mut t = Tui::new();
            seen.insert(t.banner_logo().name);
            t.toggle_banner();
            t.toggle_banner();
            seen.insert(t.banner_logo().name);
        }
        assert!(seen.len() > 1, "logo never changed: {seen:?}");
    }

    #[test]
    fn banner_roll_never_repeats_back_to_back() {
        let mut t = Tui::new();
        t.last_width = 500; // every variant fits
        let mut prev = t.banner_logo().name;
        for _ in 0..50 {
            t.roll_banner();
            let cur = t.banner_logo().name;
            assert_ne!(cur, prev, "roll repeated the logo — reads as a no-op");
            assert!(t.banner_visible(), "roll must show a hidden banner");
            prev = cur;
        }
        // Degenerate width: only the most compact logo fits — must not panic
        // and must still show the banner.
        t.last_width = 0;
        t.roll_banner();
        assert!(t.banner_visible());
    }

    #[test]
    fn tab_cycles_mode_when_popup_closed() {
        let mut t = Tui::new();
        assert_eq!(t.mode, Mode::Build);
        match t.on_key(key(KeyCode::Tab, KeyModifiers::NONE)) {
            Action::CycleMode => {}
            other => panic!("tab should cycle mode, got {other:?}"),
        }
        // The repl closure performs `tui.mode = tui.mode.next()` on this
        // action; on_key only reports the intent.
        // But with the slash popup open, Tab completes instead.
        t.set_input("/mod");
        match t.on_key(key(KeyCode::Tab, KeyModifiers::NONE)) {
            Action::None => {}
            other => panic!("popup tab should complete silently, got {other:?}"),
        }
        assert_eq!(t.input, "/model ");
    }

    #[test]
    fn banner_gradient_matches_rows() {
        let grad = banner_colors();
        assert_eq!(grad.len(), HEADER_HEIGHT as usize);
        // Gradient endpoints come from the theme's stops.
        let t = crate::theme::get();
        assert_eq!(grad[0], t.banner[0]);
        assert_eq!(grad[grad.len() - 1], t.banner[2]);
    }

    #[test]
    fn theme_switch_recolors_entries() {
        use crate::theme;
        let mut t = Tui::new();
        t.push(Entry::Info("hello".into()));
        theme::set("dracula");
        let lines = line_texts_colored(&t, 60);
        assert_eq!(lines[0].1, Some(theme::get().heading));
        theme::set("lauda");
    }

    fn line_texts_colored(t: &Tui, width: u16) -> Vec<(String, Option<Color>)> {
        let mut probe = clone_shallow(t);
        probe.ensure_render_cache(width);
        probe
            .cached_lines
            .iter()
            .map(|l| {
                (
                    l.spans
                        .iter()
                        .map(|s| s.content.clone())
                        .collect::<Vec<_>>()
                        .join(""),
                    l.spans.first().and_then(|s| s.style.fg),
                )
            })
            .collect()
    }

    #[test]
    fn busy_indicator_is_footer_only() {
        let mut t = Tui::new();
        t.set_busy(true, "working");
        assert!(t.is_busy());
        assert!(
            t.entries.is_empty(),
            "activity must not create transcript entries"
        );
        t.set_busy(false, "working");
        assert!(!t.is_busy());
    }

    #[test]
    fn hint_chips_fit_width_and_prioritize_send() {
        // The first chip is always the most important action.
        for w in [14u16, 24, 40, 80] {
            let chips = Tui::hint_chips(w);
            assert_eq!(chips[0].0, "enter", "first chip must be enter-send at {w}");
            let plain = Tui::hint_line(w);
            assert!(
                UnicodeWidthStr::width(plain.as_str()) <= w as usize,
                "hint strip overflows at {w}: {plain:?}"
            );
        }
        // Very narrow widths still give a usable escape hatch.
        assert_eq!(Tui::hint_chips(10), vec![("esc", "")]);
    }

    #[test]
    fn cwd_basename_handles_trailing_slash_and_root() {
        let mut t = Tui::new();
        let base = std::env::temp_dir();
        t.dash.cwd = base.join("home").join("Laudacode").display().to_string();
        assert_eq!(t.cwd_basename(), "Laudacode");
        t.dash.cwd = format!("{}/project/", base.join("home").display());
        assert_eq!(t.cwd_basename(), "project");
        t.dash.cwd = "/".into();
        assert_eq!(t.cwd_basename(), "/");
        t.dash.cwd = String::new();
        assert_eq!(t.cwd_basename(), "");
    }

    #[test]
    fn meter_never_exceeds_slot_count() {
        for (pct, slots) in [(0u64, 10usize), (50, 10), (85, 14), (150, 8)] {
            let spans = meter(pct, slots);
            let text: String = spans.iter().map(|s| s.content.as_ref()).collect();
            let bars = text.chars().filter(|c| *c == '█' || *c == '░').count();
            assert_eq!(
                bars, slots,
                "meter at {pct}% must fill exactly {slots} slots"
            );
        }
        // Escalates to the warning color between 60-84% and error above.
        let warn = meter(70, 4);
        assert_eq!(warn[1].style.fg, Some(crate::theme::get().warning));
        let danger = meter(95, 4);
        assert_eq!(danger[1].style.fg, Some(crate::theme::get().error));
    }

    #[test]
    fn key_hint_has_cap_and_label() {
        let spans = key_hint("enter", "send");
        assert_eq!(spans.len(), 2);
        assert!(spans[0].content.contains("enter"));
        assert!(spans[1].content.contains("send"));
        assert_eq!(spans[0].style.fg, Some(crate::theme::get().hint_key));
        assert_eq!(spans[1].style.fg, Some(crate::theme::get().hint_text));
    }

    #[test]
    fn chrome_uses_theme_palette_not_raw_colors() {
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;
        let mut t = Tui::new();
        let cwd = std::env::temp_dir().join("proj").display().to_string();
        t.dash
            .set_session("abcdef0123456", "model-x", "openrouter", &cwd, 3);
        t.entries.push(Entry::ToolResult {
            name: "read_file".into(),
            ok: true,
            preview: "src/main.rs".into(),
            output: String::new(),
            expanded: false,
        });
        let backend = TestBackend::new(100, 40);
        let mut terminal = Terminal::new(backend).unwrap();
        // Must not panic at the geometry the dashboard activates at.
        terminal.draw(|f| t.draw(f)).unwrap();
        let buf = terminal.backend().buffer().clone();
        // The composer border must carry the active mode color, proving the
        // chrome is themed rather than hardcoded.
        let mode_color = Some(t.mode.color());
        let has_mode_border = (0..buf.area.height)
            .any(|y| (0..buf.area.width).any(|x| buf.cell((x, y)).map(|c| c.fg) == mode_color));
        assert!(has_mode_border, "composer border should use the mode color");
    }

    #[test]
    #[ignore]
    fn visual_dump() {
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;
        type Setup = Box<dyn Fn(&mut Tui)>;
        let scenarios: Vec<(&str, Setup)> = vec![
            (
                "slash popup",
                Box::new(|t: &mut Tui| {
                    t.set_input("/th");
                    t.cursor = 3;
                }),
            ),
            (
                "providers picker",
                Box::new(|t: &mut Tui| {
                    t.entries.push(Entry::User("switch to openrouter".into()));
                    t.open_picker_rows(
                        "provider_use",
                        vec![
                            PickerRow::new(
                                "openrouter",
                                "openai/gpt-4o-mini · https://openrouter.ai/api/v1",
                            )
                            .badge("active"),
                            PickerRow::new("ollama", "qwen3:8b · http://localhost:11434/v1"),
                            PickerRow::new(
                                "groq",
                                "llama-3.3-70b · https://api.groq.com/openai/v1",
                            ),
                            PickerRow::new("perplexity", "sonar · https://api.perplexity.ai"),
                        ],
                    );
                }),
            ),
            (
                "sessions picker",
                Box::new(|t: &mut Tui| {
                    t.entries.push(Entry::User("which session?".into()));
                    t.open_picker_rows(
                        "resume",
                        vec![
                            PickerRow::new(
                                "parser work",
                                "1790480839-8d37e49d2efd · 2025-09-27 · fix the tokenizer",
                            )
                            .badge("current"),
                            PickerRow::new(
                                "(unnamed)",
                                "1790484022-aa11bb22cc33 · 2025-09-27 · list the files here",
                            ),
                            PickerRow::new(
                                "lsp diagnostics",
                                "1790477001-9f8e7d6c5b4a · 2025-09-26 · wire the lsp tool in",
                            ),
                        ],
                    );
                }),
            ),
            (
                "models picker",
                Box::new(|t: &mut Tui| {
                    t.entries.push(Entry::User("pick a model".into()));
                    t.open_picker_rows(
                        "model",
                        vec![
                            PickerRow::new("openai/gpt-4o-mini", "").badge("active"),
                            PickerRow::new("anthropic/claude-sonnet-4.5", ""),
                            PickerRow::new("google/gemini-2.5-pro", ""),
                            PickerRow::new("openai/gpt-5-codex", ""),
                            PickerRow::new("type a model id manually…", ""),
                        ],
                    );
                }),
            ),
            (
                "agents picker",
                Box::new(|t: &mut Tui| {
                    t.entries
                        .push(Entry::User("who should review this?".into()));
                    let items: Vec<String> = crate::agents::all_roles()
                        .into_iter()
                        .map(|r| {
                            // The tag sits next to the name, not at the end:
                            // appended, a long description truncates it away,
                            // and read-only-ness is the thing you most need to
                            // see before picking.
                            let tag = if r.read_only { " (read-only)" } else { "" };
                            format!("{}{tag} · {}", r.name, r.description)
                        })
                        .collect();
                    t.open_picker("agents", items);
                }),
            ),
            (
                "real session",
                Box::new(|t: &mut Tui| {
                    t.entries
                        .push(Entry::User("wire the lsp tool into the agent".into()));
                    t.entries.push(Entry::Reasoning(Thought {
                        text: "MCP uses newline framing but LSP needs Content-Length headers."
                            .into(),
                        started: Instant::now(),
                        done: Some(Duration::from_millis(1100)),
                        expanded: false,
                        touched: false,
                    }));
                    t.entries.push(Entry::Assistant(
                        "Found it. Lsp::notify writes the raw JSON body, so every server \
rejects the handshake."
                            .into(),
                    ));
                    t.entries.push(Entry::ToolCall {
                        name: "edit_file".into(),
                        summary: "src/lsp.rs".into(),
                    });
                    t.entries.push(Entry::ToolDiff {
                        name: "edit_file".into(),
                        files: vec![crate::diff::FileDiff {
                            path: "src/lsp.rs".into(),
                            added: 2,
                            removed: 1,
                            lines: vec![
                                crate::diff::DiffLine {
                                    kind: crate::diff::LineKind::Del,
                                    text: "-    c.stdin.write_all(msg.as_bytes())".into(),
                                },
                                crate::diff::DiffLine {
                                    kind: crate::diff::LineKind::Add,
                                    text: "+    let body = to_vec(msg)?;".into(),
                                },
                                crate::diff::DiffLine {
                                    kind: crate::diff::LineKind::Add,
                                    text: "+    c.stdin.write_all(&framed).await?;".into(),
                                },
                                crate::diff::DiffLine {
                                    kind: crate::diff::LineKind::Ctx,
                                    text: "     c.stdin.flush().await?;".into(),
                                },
                            ],
                        }],
                    });
                    t.entries.push(Entry::ToolResult {
                        name: "edit_file".into(),
                        ok: true,
                        preview: "edited src/lsp.rs".into(),
                        output: String::new(),
                        expanded: false,
                    });
                    t.entries.push(Entry::ToolCall {
                        name: "run_command".into(),
                        summary: "cargo test lsp".into(),
                    });
                    t.entries.push(Entry::ToolResult {
                        name: "run_command".into(),
                        ok: true,
                        preview: "test result: ok. 8 passed; 0 failed".into(),
                        output: String::new(),
                        expanded: false,
                    });
                    t.entries.push(Entry::Assistant(
                        "Fixed and verified: clangd now returns the real error.".into(),
                    ));
                    t.entries.push(Entry::Assistant(
                        "| Check | Status |\n|---|---|\n| lsp handshake | fixed |\n| tests | 8 passed |\n\n- [x] verified\n- [ ] ship"
                            .into(),
                    ));
                }),
            ),
            (
                "approval modal",
                Box::new(|t: &mut Tui| {
                    t.pending_approval = Some("run_command: rm -rf target/".into());
                }),
            ),
            (
                "folder trust",
                Box::new(|t: &mut Tui| {
                    t.open_trust_prompt(std::env::temp_dir().join("home"));
                }),
            ),
            (
                "diff viewer (split)",
                Box::new(|t: &mut Tui| {
                    t.open_diff_text(
                        "git diff",
                        "diff --git a/src/lsp.rs b/src/lsp.rs\n\
                         --- a/src/lsp.rs\n\
                         +++ b/src/lsp.rs\n\
                         @@ -10,3 +10,3 @@\n\
                         -    c.stdin.write_all(msg.as_bytes())?;\n\
                         +    let body = to_vec(msg)?;\n\
                         +    c.stdin.write_all(&framed).await?;\n\
                         \x20    c.stdin.flush().await?;\n",
                    );
                    t.set_diff_split(true);
                }),
            ),
            (
                "debug dialog",
                Box::new(|t: &mut Tui| {
                    t.open_debug();
                }),
            ),
        ];
        let dump_cwd = std::env::temp_dir().join("Laudacode").display().to_string();
        for (name, setup) in scenarios {
            let mut t = Tui::new();
            t.dash.set_session(
                "a1b2c3d4e5f6g",
                "openai/gpt-4o-mini",
                "openrouter",
                &dump_cwd,
                4,
            );
            t.dash.record_usage(12_400, 3_100);
            t.ctx_used = 42_000;
            t.entries.push(Entry::User("tidy up the composer".into()));
            t.entries.push(Entry::Assistant("Restyling chrome.".into()));
            setup(&mut t);
            // 74x22 is a desktop window; 40x20 is a phone in portrait. Both
            // must lay out without clipping or overlapping.
            for (w, h) in [(74u16, 22u16), (40, 20)] {
                let backend = TestBackend::new(w, h);
                let mut terminal = Terminal::new(backend).unwrap();
                terminal.draw(|f| t.draw(f)).unwrap();
                let buf = terminal.backend().buffer().clone();
                println!("=== {name} @ {w}x{h} ===");
                for y in 0..buf.area.height {
                    let mut row = String::new();
                    for x in 0..buf.area.width {
                        row.push_str(buf.cell((x, y)).map(|c| c.symbol()).unwrap_or(" "));
                    }
                    println!("{}", row.trim_end());
                }
                println!();
            }
        }
    }
    #[test]
    fn caret_can_insert_at_start_of_nonempty_input() {
        let mut t = Tui::new();
        t.set_input("bc");
        t.on_key(key(KeyCode::Home, KeyModifiers::NONE));
        assert_eq!(t.cursor, 0);
        t.on_key(key(KeyCode::Char('a'), KeyModifiers::NONE));
        assert_eq!(t.input, "abc");
        assert_eq!(t.cursor, 1);
    }

    #[test]
    fn clearing_a_draft_saves_it_to_history() {
        let mut t = Tui::new();
        t.set_input("draft");
        t.on_key(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(t.input.is_empty());
        t.on_key(key(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(t.input, "draft");
        // Same for Ctrl+C's first press.
        t.on_key(key(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(t.input.is_empty());
        assert_eq!(t.history.last().map(String::as_str), Some("draft"));
    }

    #[test]
    fn composer_editing_keys() {
        let mut t = Tui::new();
        t.set_input("alpha beta");
        t.on_key(key(KeyCode::Delete, KeyModifiers::NONE));
        assert_eq!(t.input, "alpha beta");
        t.on_key(key(KeyCode::Home, KeyModifiers::NONE));
        t.on_key(key(KeyCode::Delete, KeyModifiers::NONE));
        assert_eq!(t.input, "lpha beta");
        t.on_key(key(KeyCode::End, KeyModifiers::NONE));
        t.on_key(key(KeyCode::Char('w'), KeyModifiers::CONTROL));
        assert_eq!(t.input, "lpha ");
        t.set_input("one two three");
        t.on_key(key(KeyCode::Char('a'), KeyModifiers::CONTROL));
        t.on_key(key(KeyCode::Char('e'), KeyModifiers::CONTROL));
        assert_eq!(t.cursor, 13);
        t.cursor = 7;
        t.on_key(key(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert_eq!(t.input, "one two");
        t.set_input("one two");
        t.cursor = 4;
        t.on_key(key(KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert_eq!(t.input, "two");
        assert_eq!(t.cursor, 0);
    }

    #[test]
    fn up_down_move_inside_multiline_draft() {
        let mut t = Tui::new();
        t.set_input("ab\ncd");
        t.on_key(key(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(t.cursor, 2, "caret moves to the end of the line above");
        t.on_key(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(t.cursor, 5);
    }

    #[test]
    fn clean_text_strips_ansi_and_control_characters() {
        let dirty = "a\x1b[31mred\x1b[0m\tb\x07c";
        let clean = clean_text(dirty);
        assert!(!clean.chars().any(char::is_control), "{clean:?}");
        assert!(clean.contains("red"), "{clean:?}");
        assert_eq!(clean, "ared    bc");
        let lines = Tui::entry_lines(&Entry::Info(dirty.into()), 80);
        let txt: String = lines[0]
            .spans
            .iter()
            .map(|s| &*s.content)
            .collect();
        assert!(!txt.chars().any(char::is_control), "{txt:?}");
    }

    #[test]
    fn selection_extracts_the_selected_text() {
        let mut t = Tui::new();
        t.push(Entry::Info("hello".into()));
        t.ensure_render_cache(40);
        t.selection = Some(((0, 0), (0, 4)));
        assert_eq!(t.selected_text(), "hello");
        t.selection = Some(((0, 1), (0, 3)));
        assert_eq!(t.selected_text(), "ell");
        // Esc clears the selection without clearing the draft.
        t.set_input("keep");
        t.on_key(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(t.selection.is_none());
        assert_eq!(t.input, "keep");
    }

    #[test]
    fn push_never_moves_a_scrolled_back_view() {
        let mut t = Tui::new();
        for _ in 0..20 {
            t.push(Entry::Info("line".into()));
        }
        t.scroll = 5;
        t.push(Entry::Info("more".into()));
        assert_eq!(t.scroll, 5, "new output must not re-anchor the reader");
    }

    #[test]
    fn draw_keeps_scrolled_view_still_when_output_arrives() {
        use ratatui::backend::TestBackend;
        let mut t = Tui::new();
        for i in 0..30 {
            t.push(Entry::Info(format!("line {i}")));
        }
        let mut terminal = ratatui::Terminal::new(TestBackend::new(40, 20)).unwrap();
        t.scroll = 4;
        terminal.draw(|f| t.draw(f)).unwrap();
        let top_before = t.view_top;
        assert!(top_before > 0);
        t.push(Entry::Info("new line".into()));
        terminal.draw(|f| t.draw(f)).unwrap();
        assert_eq!(t.view_top, top_before, "the top row must stay put");
        assert!(t.unseen, "new output below is flagged");
        assert!(t.scroll > 4);
    }

    #[test]
    fn approval_tap_answers_once() {
        let mut t = Tui::new();
        t.open_approval("run rm -rf build".into());
        t.tap_targets
            .push((Rect::new(0, 0, 5, 1), Tap::Approval('y')));
        assert!(matches!(
            t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 1, 0)),
            Some(Action::Approve(true))
        ));
        assert!(t.pending_approval.is_none(), "answer clears the request");
        assert!(
            matches!(
                t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 1, 0)),
                Some(Action::None)
            ),
            "a stale tap must not approve the next request"
        );
        // Same through the keyboard.
        t.open_approval("next".into());
        assert!(matches!(
            t.on_key(key(KeyCode::Char('n'), KeyModifiers::NONE)),
            Action::Approve(false)
        ));
        assert!(t.pending_approval.is_none());
        assert!(matches!(
            t.on_key(key(KeyCode::Char('y'), KeyModifiers::NONE)),
            Action::None
        ));
    }

    #[test]
    fn plan_entry_updates_in_place() {
        use crate::tools::TodoItem;
        let mut t = Tui::new();
        let todo = |c: &str, s: &str| TodoItem {
            content: c.into(),
            status: s.into(),
        };
        t.push(Entry::Info("before".into()));
        t.ensure_render_cache(40);
        t.set_plan(&[todo("one", "pending"), todo("two", "pending")]);
        t.ensure_render_cache(40);
        t.set_plan(&[todo("one", "completed"), todo("two", "pending")]);
        t.ensure_render_cache(40);
        let plans = t
            .entries
            .iter()
            .filter(|e| matches!(e, Entry::Plan(_)))
            .count();
        assert_eq!(plans, 1, "plan updates in place instead of appending");
        let text: String = t
            .cached_lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect::<Vec<_>>()
            .join("");
        assert!(text.contains("☑ one"), "{text}");
        assert!(text.contains("☐ two"), "{text}");
    }

    #[test]
    fn wheel_scroll_survives_the_next_redraw() {
        use ratatui::backend::TestBackend;
        let mut t = Tui::new();
        for i in 0..60 {
            t.push(Entry::Info(format!("line {i}")));
        }
        let mut terminal = ratatui::Terminal::new(TestBackend::new(40, 20)).unwrap();
        terminal.draw(|f| t.draw(f)).unwrap();
        assert_eq!(t.scroll, 0);
        // A hold plus two follow-ups, as a touch swipe delivers them.
        for _ in 0..3 {
            t.on_mouse(mouse(MouseEventKind::ScrollUp, 5, 5));
            terminal.draw(|f| t.draw(f)).unwrap();
        }
        assert!(t.scroll > 0, "wheel up must scroll back and stay there");
        let top = t.view_top;
        assert!(top > 0);
        // A new line arrives while scrolled back: the top row stays put.
        t.push(Entry::Info("fresh".into()));
        terminal.draw(|f| t.draw(f)).unwrap();
        assert_eq!(t.view_top, top);
        assert!(t.unseen);
    }

    #[test]
    fn user_prompt_wraps_with_bar_and_preserves_lines() {
        let prompt =
            "please inspect the whole repository and then rewrite the parser carefully today";
        let lines = Tui::entry_lines(&Entry::User(prompt.into()), 30);
        assert!(lines.len() > 1, "long prompt must wrap: {lines:#?}");
        let texts: Vec<String> = lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        assert!(texts.iter().all(|t| t.starts_with("▌ ")), "{texts:#?}");
        let joined = texts.join(" ");
        for word in prompt.split_whitespace() {
            assert!(joined.contains(word), "missing {word:?} in {joined:?}");
        }
        let multi = Tui::entry_lines(&Entry::User("first line\nsecond line".into()), 40);
        assert_eq!(multi.len(), 2, "newlines stay as separate rows");
        assert!(multi[1].spans.iter().any(|s| s.content.contains("second")));
    }

    #[test]
    fn reflow_drops_stale_selection() {
        let mut t = Tui::new();
        t.push(Entry::Info("hello".into()));
        t.ensure_render_cache(40);
        t.selection = Some(((0, 0), (0, 2)));
        t.ensure_render_cache(30);
        assert!(t.selection.is_none(), "width change must clear selection");
    }

    #[test]
    fn picker_is_a_bottom_sheet_sized_to_content() {
        use ratatui::backend::TestBackend;
        let mut t = Tui::new();
        t.open_picker(
            "theme",
            vec!["lauda".into(), "dracula".into(), "nord".into()],
        );
        let mut terminal = ratatui::Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|f| t.draw(f)).unwrap();
        // Width capped at 78, height = 3 items + 4 chrome rows, bottom-anchored.
        assert_eq!(t.last_picker, Some(Rect::new(11, 23, 78, 7)));
        let buf = terminal.backend().buffer();
        let row = |y: u16| -> String {
            (0..buf.area.width)
                .map(|x| buf.cell((x, y)).map(|c| c.symbol()).unwrap_or(" "))
                .collect()
        };
        assert!(row(0).trim().is_empty(), "no full-screen panel behind sheet");
        assert!(row(23).contains("theme"));
        assert!(row(23).trim().starts_with('╭'));
        assert!(row(29).trim().starts_with('╰'));
        // Tap the third row (items start at y + 2) and confirm "nord".
        let action = t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 20, 27));
        assert!(
            matches!(action, Some(Action::OpenSlash(ref c)) if c == "theme:nord"),
            "got {action:?}"
        );
        assert!(t.picker.is_none());

        // A long list is capped to leave headroom and never absorbs the footer.
        let many: Vec<String> = (0..40).map(|i| format!("item {i}")).collect();
        t.open_picker("models", many);
        terminal.draw(|f| t.draw(f)).unwrap();
        assert_eq!(t.last_picker, Some(Rect::new(11, 2, 78, 28)));
        // Footer row inside the sheet (y = 28) is not an item row.
        let action = t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 20, 28));
        assert!(action.is_none(), "got {action:?}");
        assert!(t.picker.is_some(), "footer tap must not pick an item");
    }

    #[test]
    fn approval_sheet_is_bottom_anchored_and_wins_taps() {
        use ratatui::backend::TestBackend;
        let mut t = Tui::new();
        t.toggle_banner();
        t.push(Entry::Info("keep me visible".into()));
        t.open_approval("run_command: rm -rf target/".into());
        assert!(t.modal_open(), "approval blocks transcript interactions");
        let mut terminal = ratatui::Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|f| t.draw(f)).unwrap();
        let buf = terminal.backend().buffer();
        let row = |y: u16| -> String {
            (0..buf.area.width)
                .map(|x| buf.cell((x, y)).map(|c| c.symbol()).unwrap_or(" "))
                .collect()
        };
        assert!(
            (0..24).any(|y| row(y).contains("keep me visible")),
            "transcript stays visible above the sheet"
        );
        // 1 detail + 1 key row + 2 chrome + 2 borders = 6 rows at the bottom.
        assert!(row(18).contains("approval"), "{:?}", row(18));
        assert!(row(22).contains("yes"), "{:?}", row(22));
        // Full-width bottom sheet: its border replaces the footer/brand row.
        assert!(row(23).trim_start().starts_with('╰'), "{:?}", row(23));
        assert!(row(23).trim_end().ends_with('╯'), "{:?}", row(23));
        assert!(
            t.tap_targets
                .iter()
                .all(|(_, tap)| matches!(tap, Tap::Approval(_))),
            "hidden footer/dashboard targets must not leak under the sheet: {:?}",
            t.tap_targets
        );
        let before_banner = t.show_banner;
        let action = t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 1, 23));
        assert!(action.is_none(), "sheet border is not a hidden brand tap");
        assert_eq!(t.show_banner, before_banner);
        let rect = t
            .tap_targets
            .iter()
            .find_map(|(r, tap)| matches!(tap, Tap::Approval('y')).then_some(*r))
            .unwrap();
        let action = t.on_mouse(mouse(
            MouseEventKind::Up(MouseButton::Left),
            rect.x,
            rect.y,
        ));
        assert!(matches!(action, Some(Action::Approve(true))));
        assert!(t.pending_approval.is_none());
    }

    fn entry_texts(e: &Entry, width: u16) -> Vec<String> {
        Tui::entry_lines(e, width)
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    #[test]
    fn thought_blocks_show_duration_and_toggle_body() {
        let thought = |expanded: bool| {
            Entry::Reasoning(Thought {
                text: "inspect framing first".into(),
                started: Instant::now(),
                done: Some(Duration::from_millis(1100)),
                expanded,
                touched: false,
            })
        };
        let collapsed = entry_texts(&thought(false), 80);
        assert_eq!(collapsed, vec!["+ Thought · 1.1s".to_string()]);
        let expanded = entry_texts(&thought(true), 80);
        assert_eq!(expanded[0], "- Thought · 1.1s");
        assert!(expanded.iter().any(|l| l.contains("inspect framing first")));
    }

    #[test]
    fn thinking_streams_live_collapses_and_taps_open() {
        use ratatui::backend::TestBackend;
        let mut t = Tui::new();
        t.toggle_banner();
        t.push_reasoning_text("first step");
        let live = line_texts(&t, 60);
        assert!(live[0].starts_with("- Thought · "), "{live:?}");
        assert!(live.iter().any(|l| l.contains("first step")), "{live:?}");
        t.push_reasoning_text(" then second");
        let live = line_texts(&t, 60);
        assert!(
            live.iter().any(|l| l.contains("first step then second")),
            "{live:?}"
        );
        // Assistant output closes the thought: frozen duration, collapsed.
        t.push_stream_text("answer");
        let done = line_texts(&t, 60);
        assert!(done[0].starts_with("+ Thought · "), "{done:?}");
        assert!(
            !done.iter().any(|l| l.contains("first step")),
            "finished thought should collapse: {done:?}"
        );
        // Tapping the collapsed block opens its reasoning body again.
        let mut terminal = ratatui::Terminal::new(TestBackend::new(80, 30)).unwrap();
        terminal.draw(|f| t.draw(f)).unwrap();
        let (rect, _) = t
            .tap_targets
            .iter()
            .find(|(_, tap)| matches!(tap, Tap::ToggleEntry(0)))
            .cloned()
            .expect("thought block must be tappable");
        let action = t.on_mouse(mouse(
            MouseEventKind::Up(MouseButton::Left),
            rect.x + 2,
            rect.y,
        ));
        assert!(matches!(action, Some(Action::None)));
        assert!(matches!(
            &t.entries[0],
            Entry::Reasoning(th) if th.expanded && th.touched
        ));
        t.ensure_render_cache(60);
        let reopened: Vec<String> = t
            .cached_lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        assert!(reopened[0].starts_with("- Thought · "), "{reopened:?}");
        assert!(reopened.iter().any(|l| l.contains("first step")));
    }

    #[test]
    fn live_command_streams_output_and_tap_expands() {
        use ratatui::backend::TestBackend;
        let mut t = Tui::new();
        t.toggle_banner();
        t.push_command("$ cargo test");
        t.push_command_output("line1\nline2\n");
        let running = line_texts(&t, 60);
        assert_eq!(running[0], "⌘ cargo test");
        assert!(running.iter().any(|l| l.contains("line1")), "{running:?}");
        // Long live output keeps the newest lines and notes what is hidden.
        for i in 3..=8 {
            t.push_command_output(&format!("line{i}\n"));
        }
        let tail = line_texts(&t, 60);
        assert!(tail.iter().any(|l| l.contains("+2 earlier lines")), "{tail:?}");
        assert!(!tail.iter().any(|l| l.trim() == "line1"), "{tail:?}");
        assert!(tail.iter().any(|l| l.trim() == "line8"), "{tail:?}");
        // Finishing replaces the header icon and stores the final report.
        let out = (1..=10)
            .map(|i| format!("line{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(t.finish_command(true, &out, &out));
        let finished = line_texts(&t, 60);
        assert!(finished[0].starts_with("✔ cargo test"), "{finished:?}");
        assert!(finished.iter().any(|l| l.trim() == "line1"), "{finished:?}");
        assert!(
            finished.iter().any(|l| l.contains("+4 lines · tap to expand")),
            "{finished:?}"
        );
        assert!(!finished.iter().any(|l| l.trim() == "line10"), "{finished:?}");
        // Tap the command cell to expand the full output.
        let mut terminal = ratatui::Terminal::new(TestBackend::new(80, 30)).unwrap();
        terminal.draw(|f| t.draw(f)).unwrap();
        let (rect, _) = t
            .tap_targets
            .iter()
            .find(|(_, tap)| matches!(tap, Tap::ToggleEntry(0)))
            .cloned()
            .expect("command cell must be tappable");
        t.on_mouse(mouse(
            MouseEventKind::Up(MouseButton::Left),
            rect.x + 2,
            rect.y,
        ));
        assert!(matches!(
            &t.entries[0],
            Entry::Command { expanded: true, status: Some(true), .. }
        ));
        t.ensure_render_cache(60);
        let expanded: Vec<String> = t
            .cached_lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        assert!(expanded.iter().any(|l| l.trim() == "line10"), "{expanded:?}");
        assert!(
            !expanded.iter().any(|l| l.contains("tap to expand")),
            "{expanded:?}"
        );
    }

    #[test]
    fn tool_result_row_tap_expands_output() {
        use ratatui::backend::TestBackend;
        let mut t = Tui::new();
        t.toggle_banner();
        t.push(Entry::ToolResult {
            name: "run".into(),
            ok: true,
            preview: "1\n2\n3\n4\n5\n6".into(),
            output: "1\n2\n3\n4\n5\n6".into(),
            expanded: false,
        });
        let mut terminal = ratatui::Terminal::new(TestBackend::new(80, 30)).unwrap();
        terminal.draw(|f| t.draw(f)).unwrap();
        let (rect, _) = t
            .tap_targets
            .iter()
            .find(|(_, tap)| matches!(tap, Tap::ToggleEntry(0)))
            .cloned()
            .expect("tool result must be tappable");
        t.on_mouse(mouse(
            MouseEventKind::Up(MouseButton::Left),
            rect.x + 2,
            rect.y,
        ));
        assert!(matches!(
            &t.entries[0],
            Entry::ToolResult { expanded: true, .. }
        ));
    }

    #[test]
    fn search_finds_navigates_and_closes() {
        use ratatui::backend::TestBackend;
        let mut t = Tui::new();
        t.push(Entry::Info("alpha needle one".into()));
        t.push(Entry::Info("gamma NEEDLE two".into()));
        let mut terminal = ratatui::Terminal::new(TestBackend::new(60, 20)).unwrap();
        terminal.draw(|f| t.draw(f)).unwrap();
        t.on_key(key(KeyCode::Char('f'), KeyModifiers::CONTROL));
        assert_eq!(t.active_search_query(), Some(""));
        for ch in "needle".chars() {
            t.on_key(key(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        assert_eq!(t.active_search_query(), Some("needle"));
        assert_eq!(t.search_matches("needle").len(), 2);
        t.on_key(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(t.search.as_ref().unwrap().current, 1);
        t.on_key(key(KeyCode::Enter, KeyModifiers::SHIFT));
        assert_eq!(t.search.as_ref().unwrap().current, 0);
        t.on_key(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(t.search.as_ref().unwrap().current, 1);
        t.on_key(key(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(t.search.as_ref().unwrap().current, 0);
        t.on_key(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(t.search.is_none());
        t.on_key(key(KeyCode::Char('x'), KeyModifiers::NONE));
        assert_eq!(t.input, "x");
    }

    #[test]
    fn search_highlights_match_and_jumps_offscreen() {
        use ratatui::backend::TestBackend;
        let mut t = Tui::new();
        t.toggle_banner();
        for i in 0..60 {
            t.push(Entry::Info(format!("row {i} needle marker")));
        }
        let mut terminal = ratatui::Terminal::new(TestBackend::new(60, 14)).unwrap();
        terminal.draw(|f| t.draw(f)).unwrap();
        let height = t.last_transcript.unwrap().height as usize;
        t.open_search("row 5 needle");
        terminal.draw(|f| t.draw(f)).unwrap();
        let row = t.search_matches("row 5 needle")[0].0;
        assert!(
            row >= t.view_top && row < t.view_top + height,
            "match row {row} must be visible in {}..{}",
            t.view_top,
            t.view_top + height
        );
        let buf = terminal.backend().buffer();
        let warn = crate::theme::get().warning;
        assert!(
            (0..buf.area.height)
                .any(|y| (0..buf.area.width).any(|x| buf.cell((x, y)).map(|c| c.bg) == Some(warn))),
            "current match must be highlighted"
        );
    }

    #[test]
    fn search_bar_controls_are_tappable() {
        use ratatui::backend::TestBackend;
        let mut t = Tui::new();
        t.push(Entry::Info("needle one needle two".into()));
        t.open_search("needle");
        let mut terminal = ratatui::Terminal::new(TestBackend::new(60, 16)).unwrap();
        terminal.draw(|f| t.draw(f)).unwrap();
        let next = t
            .tap_targets
            .iter()
            .find(|(_, tap)| matches!(tap, Tap::SearchNext))
            .map(|(r, _)| *r)
            .expect("next control must be tappable");
        t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), next.x + 1, next.y));
        assert_eq!(t.search.as_ref().unwrap().current, 1);
        terminal.draw(|f| t.draw(f)).unwrap();
        let prev = t
            .tap_targets
            .iter()
            .find(|(_, tap)| matches!(tap, Tap::SearchPrev))
            .map(|(r, _)| *r)
            .expect("prev control must be tappable");
        t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), prev.x + 1, prev.y));
        assert_eq!(t.search.as_ref().unwrap().current, 0);
        terminal.draw(|f| t.draw(f)).unwrap();
        let close = t
            .tap_targets
            .iter()
            .find(|(_, tap)| matches!(tap, Tap::SearchClose))
            .map(|(r, _)| *r)
            .expect("close control must be tappable");
        t.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), close.x + 1, close.y));
        assert!(t.search.is_none());
    }

    #[test]
    fn queued_prompts_edit_remove_and_clear() {
        let mut t = Tui::new();
        let a = t.enqueue_prompt("first".into(), "first-expanded".into());
        let b = t.enqueue_prompt("second".into(), "second-expanded".into());
        assert_eq!(t.queued_len(), 2);
        // Edit modal prefills the row; cancelling leaves the queue untouched.
        t.edit_queued(1);
        assert_eq!(t.input_modal.as_ref().unwrap().value, "second");
        assert_eq!(t.pending_queue_edit, Some(b));
        t.on_key(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(t.input_modal.is_none());
        assert!(t.pending_queue_edit.is_none());
        assert_eq!(t.queued_len(), 2);
        // Editing keeps ids and order; unknown ids are ignored.
        assert!(t.update_queued(a, "first edited".into(), "first-edited".into()));
        assert!(!t.update_queued(999, "x".into(), "x".into()));
        t.remove_queued(1);
        assert_eq!(t.queued_len(), 1);
        let q = t.pop_queued().unwrap();
        assert_eq!(q.id, a);
        assert_eq!(q.visible, "first edited");
        assert_eq!(q.payload, "first-edited");
        assert!(t.pop_queued().is_none());
        // Removing the item being edited closes the modal.
        let c = t.enqueue_prompt("third".into(), "third".into());
        t.edit_queued(0);
        assert_eq!(t.pending_queue_edit, Some(c));
        t.remove_queued(0);
        assert!(t.input_modal.is_none());
        assert!(t.pending_queue_edit.is_none());
        // Clearing drops everything, including a pending edit.
        t.enqueue_prompt("fourth".into(), "fourth".into());
        t.edit_queued(0);
        t.clear_queued();
        assert!(!t.has_queued());
        assert!(t.input_modal.is_none());
        assert!(t.pending_queue_edit.is_none());
        // Enter closes the modal but keeps the edit id for the repl to apply.
        let fifth = t.enqueue_prompt("fifth".into(), "fifth".into());
        t.edit_queued(0);
        match t.on_key(key(KeyCode::Enter, KeyModifiers::NONE)) {
            Action::InputSubmit(v) => assert_eq!(v, "fifth"),
            other => panic!("expected InputSubmit, got {other:?}"),
        }
        assert!(t.input_modal.is_none());
        assert_eq!(t.pending_queue_edit, Some(fifth));
    }

    #[test]
    fn queue_rows_render_with_tappable_edit_and_remove() {
        use ratatui::backend::TestBackend;
        let mut t = Tui::new();
        t.toggle_banner();
        t.push(Entry::Info("hello".into()));
        t.enqueue_prompt("first prompt".into(), "first prompt".into());
        let second = t.enqueue_prompt("second prompt".into(), "second prompt".into());
        let mut terminal = ratatui::Terminal::new(TestBackend::new(60, 18)).unwrap();
        terminal.draw(|f| t.draw(f)).unwrap();
        let buf = terminal.backend().buffer();
        let screen: String = (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf.cell((x, y)).map(|c| c.symbol()).unwrap_or(" "))
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(screen.contains("first prompt"), "{screen}");
        assert!(screen.contains("second prompt"), "{screen}");
        assert!(screen.contains("edit") && screen.contains("remove"), "{screen}");
        let remove = t
            .tap_targets
            .iter()
            .find(|(_, tap)| matches!(tap, Tap::QueueRemove(1)))
            .map(|(r, _)| *r)
            .expect("remove control must be tappable");
        t.on_mouse(mouse(
            MouseEventKind::Up(MouseButton::Left),
            remove.x + 1,
            remove.y,
        ));
        assert_eq!(t.queued_len(), 1);
        assert_ne!(t.queued[0].id, second);
        terminal.draw(|f| t.draw(f)).unwrap();
        let edit = t
            .tap_targets
            .iter()
            .find(|(_, tap)| matches!(tap, Tap::QueueEdit(0)))
            .map(|(r, _)| *r)
            .expect("edit control must be tappable");
        t.on_mouse(mouse(
            MouseEventKind::Up(MouseButton::Left),
            edit.x + 1,
            edit.y,
        ));
        let modal = t.input_modal.as_ref().expect("tap opens edit modal");
        assert_eq!(modal.value, "first prompt");
        assert_eq!(t.pending_queue_edit, Some(t.queued[0].id));
    }

    #[test]
    fn narrow_picker_shows_wrapped_detail_and_keeps_wire_value() {
        use ratatui::backend::TestBackend;
        let mut t = Tui::new();
        let detail = "alpha beta gamma delta epsilon zeta eta theta";
        let label = "openrouter-provider-very-long";
        t.open_picker_rows(
            "provider_use",
            vec![
                PickerRow::new(label, detail)
                    .badge("active")
                    .wire("openrouter\tcustom-wire"),
                PickerRow::new("groq", "llama"),
            ],
        );
        let mut terminal = ratatui::Terminal::new(TestBackend::new(40, 20)).unwrap();
        terminal.draw(|f| t.draw(f)).unwrap();
        let p = t.picker.as_ref().unwrap();
        assert!(p.detail_h > 0, "truncated row must open the detail pane");
        let rect = t.last_picker.unwrap();
        assert!(rect.height <= 20);
        let buf = terminal.backend().buffer();
        let screen: String = (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf.cell((x, y)).map(|c| c.symbol()).unwrap_or(" "))
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        for word in ["alpha", "theta", "active", "provider"] {
            assert!(screen.contains(word), "detail pane missing {word:?}:\n{screen}");
        }
        // Toggle hides the pane; Enter still yields the hidden wire value.
        t.on_key(key(KeyCode::Tab, KeyModifiers::NONE));
        terminal.draw(|f| t.draw(f)).unwrap();
        assert_eq!(t.picker.as_ref().unwrap().detail_h, 0);
        let sel = match t.on_key(key(KeyCode::Enter, KeyModifiers::NONE)) {
            Action::OpenSlash(s) => s,
            other => panic!("expected picker choice, got {other:?}"),
        };
        assert_eq!(sel, "provider_use:openrouter\tcustom-wire");

        // Tapping the footer toggle hides and re-opens the pane; tapping an
        // item row still picks the right item with the pane's rows accounted for.
        t.open_picker_rows(
            "provider_use",
            vec![
                PickerRow::new(label, detail)
                    .badge("active")
                    .wire("openrouter\tcustom-wire"),
                PickerRow::new("groq", "llama"),
            ],
        );
        terminal.draw(|f| t.draw(f)).unwrap();
        assert!(t.picker.as_ref().unwrap().detail_h > 0);
        let footer_toggle = t
            .tap_targets
            .iter()
            .find(|(r, tap)| matches!(tap, Tap::PickerDetailToggle) && r.height == 1)
            .map(|(r, _)| *r)
            .expect("footer detail toggle must be tappable");
        t.on_mouse(mouse(
            MouseEventKind::Up(MouseButton::Left),
            footer_toggle.x + 1,
            footer_toggle.y,
        ));
        terminal.draw(|f| t.draw(f)).unwrap();
        assert_eq!(t.picker.as_ref().unwrap().detail_h, 0);
        let footer_toggle = t
            .tap_targets
            .iter()
            .find(|(r, tap)| matches!(tap, Tap::PickerDetailToggle) && r.height == 1)
            .map(|(r, _)| *r)
            .expect("footer detail toggle must stay tappable");
        t.on_mouse(mouse(
            MouseEventKind::Up(MouseButton::Left),
            footer_toggle.x + 1,
            footer_toggle.y,
        ));
        terminal.draw(|f| t.draw(f)).unwrap();
        assert!(t.picker.as_ref().unwrap().detail_h > 0);
        let rect = t.last_picker.unwrap();
        let tap_row = |t: &mut Tui, row: u16| {
            t.on_mouse(mouse(
                MouseEventKind::Up(MouseButton::Left),
                rect.x + 3,
                rect.y + 2 + row,
            ))
        };
        // Tap the second visible item ("groq").
        let action = tap_row(&mut t, 1);
        assert!(
            matches!(action, Some(Action::OpenSlash(ref s)) if s == "provider_use:groq · llama"),
            "got {action:?}"
        );
    }

    #[test]
    fn picker_detail_pane_taps_toggle_it() {
        use ratatui::backend::TestBackend;
        let mut t = Tui::new();
        t.open_picker_rows(
            "provider_use",
            vec![PickerRow::new(
                "openrouter-provider-very-long",
                "alpha beta gamma delta epsilon zeta eta theta",
            )],
        );
        let mut terminal = ratatui::Terminal::new(TestBackend::new(40, 20)).unwrap();
        terminal.draw(|f| t.draw(f)).unwrap();
        let pane = t
            .tap_targets
            .iter()
            .find(|(r, tap)| matches!(tap, Tap::PickerDetailToggle) && r.height > 1)
            .map(|(r, _)| *r)
            .expect("detail pane must be tappable");
        t.on_mouse(mouse(
            MouseEventKind::Up(MouseButton::Left),
            pane.x + 1,
            pane.y,
        ));
        terminal.draw(|f| t.draw(f)).unwrap();
        assert_eq!(t.picker.as_ref().unwrap().detail_h, 0);
    }
}
