use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

fn code_fg() -> Color {
    crate::theme::get().code_fg
}
fn code_bg() -> Color {
    crate::theme::get().code_bg
}
fn rule_c() -> Color {
    crate::theme::get().rule
}
fn theme_c() -> crate::theme::Theme {
    *crate::theme::get()
}

/// Render assistant markdown into styled transcript lines.
///
/// Supports fenced code blocks, headers, bullets, numbered lists,
/// blockquotes, horizontal rules, **bold**, *italic*, `` `code` `` and
/// [links](url) — bright palette throughout.
pub fn render_markdown(text: &str, width: usize) -> Vec<Line<'static>> {
    let w = width.max(10);
    let mut out: Vec<Line<'static>> = Vec::new();
    let mut in_code = false;
    let mut code_lang = "";
    let mut syn_state = crate::syntax::SynState::default();
    let all: Vec<&str> = text.split('\n').collect();
    let mut idx = 0usize;

    while idx < all.len() {
        let raw = all[idx];
        idx += 1;
        let line = raw.trim_end();
        let trimmed = line.trim();

        if let Some(tag) = trimmed.strip_prefix("```") {
            if !in_code {
                // Opening fence — remember the language tag (```rust …).
                let tag = tag.trim();
                code_lang = crate::syntax::lang_of(tag);
                out.push(label_rule(if tag.is_empty() { "" } else { tag }, w));
            } else {
                out.push(rule_line(w));
            }
            in_code = !in_code;
            syn_state = crate::syntax::SynState::default();
            continue;
        }
        if in_code {
            // Syntax-highlighted code row(s), padded and hard-split.
            let inner_w = w.saturating_sub(3);
            let base = Style::default().fg(code_fg()).bg(code_bg());
            let mut spans = vec![Span::styled("  ".to_string(), base)];
            spans.extend(crate::syntax::highlight_line(
                line,
                code_lang,
                &mut syn_state,
                base,
            ));
            out.extend(hard_split_spans(spans, inner_w));
            continue;
        }

        if trimmed.is_empty() {
            out.push(Line::from(String::new()));
            continue;
        }

        // Pipe tables: header row, then a |---|---| separator, then body rows.
        if trimmed.starts_with('|') && trimmed.contains('|') {
            if let Some(aligns) = all
                .get(idx)
                .and_then(|next| parse_table_separator(next.trim()))
            {
                let header = split_table_row(trimmed);
                if header.len() == aligns.len() && !header.is_empty() {
                    let mut rows = vec![header];
                    idx += 1; // separator consumed
                    while let Some(&next) = all.get(idx) {
                        let t = next.trim();
                        if !t.starts_with('|') || !t.contains('|') {
                            break;
                        }
                        rows.push(split_table_row(t));
                        idx += 1;
                    }
                    out.extend(render_table(&rows, &aligns, w));
                    continue;
                }
            }
        }

        if trimmed == "---" || trimmed == "***" {
            out.push(rule_line(w));
            continue;
        }

        // Headers → light blue, bold.
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        if hashes > 0 && hashes <= 4 && trimmed[hashes..].starts_with(' ') {
            let body = trimmed[hashes..].trim();
            out.push(Line::from(String::new()));
            out.extend(wrap_styled(
                &[Span::styled(
                    body.to_string(),
                    Style::default()
                        .fg(theme_c().heading)
                        .add_modifier(Modifier::BOLD),
                )],
                w,
            ));
            continue;
        }

        // Bullets (with nesting from leading spaces) → theme bullet colour.
        let indent = line.len() - line.trim_start().len();
        let depth = (indent / 2).min(6);
        if let Some(body) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            let t = theme_c();
            let (body, glyph, color) = if let Some(rest) = body.strip_prefix("[ ] ") {
                (rest, "☐", t.gray)
            } else if let Some(rest) = body
                .strip_prefix("[x] ")
                .or_else(|| body.strip_prefix("[X] "))
            {
                (rest, "☑", t.success)
            } else {
                (body, "•", t.bullet)
            };
            let marker = format!("{}{} ", "  ".repeat(depth), glyph);
            let spans = list_row(marker, color, parse_inline(body), w);
            out.extend(spans);
            continue;
        }

        // Numbered lists.
        let digits = trimmed.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 && trimmed[digits..].starts_with(". ") {
            let marker = format!("{}{}. ", "  ".repeat(depth), &trimmed[..digits]);
            let spans = list_row(marker, theme_c().bullet, parse_inline(&trimmed[digits + 2..]), w);
            out.extend(spans);
            continue;
        }

        // Blockquotes → italic light blue.
        if let Some(body) = trimmed.strip_prefix("> ") {
            out.extend(wrap_styled(
                &[Span::styled(
                    format!("▌ {body}"),
                    Style::default()
                        .fg(theme_c().heading)
                        .add_modifier(Modifier::ITALIC),
                )],
                w,
            ));
            continue;
        }

        out.extend(wrap_styled(&parse_inline(line), w));
    }
    out
}

/// One list item: marker on the first row, aligned spaces on continuation
/// rows (hanging indent).
fn list_row(
    marker: String,
    marker_color: Color,
    body: Vec<Span<'static>>,
    width: usize,
) -> Vec<Line<'static>> {
    let marker_w = UnicodeWidthStr::width(marker.as_str());
    let mut rows = wrap_styled(&body, width.saturating_sub(marker_w).max(4));
    if rows.is_empty() {
        return vec![Line::from(Span::styled(
            marker,
            Style::default().fg(marker_color),
        ))];
    }
    let pad = " ".repeat(marker_w);
    for (i, row) in rows.iter_mut().enumerate() {
        let mut spans = vec![Span::styled(
            if i == 0 { marker.clone() } else { pad.clone() },
            Style::default().fg(marker_color),
        )];
        spans.append(&mut row.spans);
        *row = Line::from(spans);
    }
    rows
}

fn rule_line(w: usize) -> Line<'static> {
    Line::from(Span::styled(
        format!(" {}", "─".repeat(w.saturating_sub(2).min(58))),
        Style::default().fg(rule_c()),
    ))
}

fn label_rule(label: &str, w: usize) -> Line<'static> {
    if label.is_empty() {
        return rule_line(w);
    }
    let t = theme_c();
    let used = UnicodeWidthStr::width(label) + 4;
    let rest = w.saturating_sub(used).clamp(1, 58);
    Line::from(vec![
        Span::styled(format!(" ─ {label} "), Style::default().fg(t.accent2)),
        Span::styled("─".repeat(rest), Style::default().fg(rule_c())),
    ])
}

/// Parse inline markdown (**bold**, *italic*, `` `code` ``, [link](url)).
pub fn parse_inline(text: &str) -> Vec<Span<'static>> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut buf = String::new();
    let (mut bold, mut italic, mut code) = (false, false, false);
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;

    while i < chars.len() {
        if !code && chars.get(i) == Some(&'*') && chars.get(i + 1) == Some(&'*') {
            flush(&mut spans, &mut buf, bold, italic, code);
            bold = !bold;
            i += 2;
            continue;
        }
        if chars[i] == '`' {
            flush(&mut spans, &mut buf, bold, italic, code);
            code = !code;
            i += 1;
            continue;
        }
        if !code && !bold && chars[i] == '*' {
            flush(&mut spans, &mut buf, bold, italic, code);
            italic = !italic;
            i += 1;
            continue;
        }
        if !code && chars[i] == '[' {
            let rest: String = chars[i..].iter().collect();
            if let Some((label, url, consumed)) = parse_link(&rest) {
                flush(&mut spans, &mut buf, bold, italic, code);
                let t = theme_c();
                spans.push(Span::styled(
                    label,
                    Style::default()
                        .fg(t.accent2)
                        .add_modifier(Modifier::UNDERLINED),
                ));
                spans.push(Span::styled(
                    format!(" ({url})"),
                    Style::default().fg(t.dim),
                ));
                i += consumed;
                continue;
            }
        }

        buf.push(chars[i]);
        i += 1;
    }
    flush(&mut spans, &mut buf, bold, italic, code);
    spans
}

/// Try to parse `[label](url)` at the start of `rest`.
/// Returns `(label, url, chars_consumed)`.
fn parse_link(rest: &str) -> Option<(String, String, usize)> {
    let close = rest.find("](")?;
    if close == 1 {
        return None; // empty label
    }
    let url_end = rest[close + 2..].find(')')?;
    let label = rest[1..close].to_string();
    let url = rest[close + 2..close + 2 + url_end].to_string();
    if label.contains('[') || url.is_empty() {
        return None;
    }
    Some((label, url, close + 2 + url_end + 1))
}

fn flush(spans: &mut Vec<Span<'static>>, buf: &mut String, bold: bool, italic: bool, code: bool) {
    if buf.is_empty() {
        return;
    }
    let mut style = Style::default();
    if code {
        // Inline code renders as a chip: tinted text on a darker plate.
        style = style.fg(code_fg()).bg(code_bg());
    } else {
        style = style.fg(theme_c().text);
        if bold {
            style = style.add_modifier(Modifier::BOLD);
        }
        if italic {
            style = style.add_modifier(Modifier::ITALIC);
        }
    }
    spans.push(Span::styled(std::mem::take(buf), style));
}

/// Word-wrap styled spans into rows of at most `width` display columns.
pub fn wrap_styled(spans: &[Span<'static>], width: usize) -> Vec<Line<'static>> {
    let mut rows: Vec<Vec<Span<'static>>> = vec![Vec::new()];
    let mut cur_w = 0usize;

    for span in spans {
        for word in split_keep_spaces(&span.content) {
            let ww = UnicodeWidthStr::width(word.as_str());
            if cur_w > 0 && cur_w + ww > width && word != " " {
                rows.push(Vec::new());
                cur_w = 0;
                let word = word.trim_start().to_string();
                let ww = UnicodeWidthStr::width(word.as_str());
                rows.last_mut()
                    .unwrap()
                    .push(Span::styled(word, span.style));
                cur_w += ww;
            } else {
                rows.last_mut()
                    .unwrap()
                    .push(Span::styled(word, span.style));
                cur_w += ww;
            }
        }
    }
    rows.into_iter()
        .filter(|r| !r.is_empty())
        .map(|r| {
            Line::from(
                r.into_iter()
                    .map(|s| Span::styled(s.content, s.style))
                    .collect::<Vec<Span<'static>>>(),
            )
        })
        .collect()
}

/// Split into word tokens, keeping spaces attached to the preceding word so
/// reassembly preserves spacing.
fn split_keep_spaces(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in s.chars() {
        cur.push(ch);
        if ch == ' ' {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Hard-split styled spans into rows of at most `width` display columns,
/// preserving per-span styles across the split.
fn hard_split_spans(spans: Vec<Span<'static>>, width: usize) -> Vec<Line<'static>> {
    let mut rows: Vec<Vec<Span<'static>>> = vec![Vec::new()];
    let mut cur_w = 0usize;
    for span in spans {
        for ch in span.content.chars() {
            let cw = UnicodeWidthStr::width(ch.to_string().as_str());
            if cur_w + cw > width && width > 0 {
                rows.push(Vec::new());
                cur_w = 0;
            }
            rows.last_mut()
                .unwrap()
                .push(Span::styled(ch.to_string(), span.style));
            cur_w += cw;
        }
    }
    rows.into_iter().map(Line::from).collect()
}


#[derive(Clone, Copy, PartialEq, Eq)]
enum Align {
    Left,
    Right,
    Center,
}

// shortcut: pipes split cells even inside inline code spans; escape-aware
// splitting can wait until a real model table needs it.
fn split_table_row(s: &str) -> Vec<String> {
    let t = s.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    t.split('|').map(|c| c.trim().to_string()).collect()
}

fn parse_table_separator(s: &str) -> Option<Vec<Align>> {
    if !s.contains('|') {
        return None;
    }
    let cells = split_table_row(s);
    if cells.is_empty() {
        return None;
    }
    let mut aligns = Vec::with_capacity(cells.len());
    for c in &cells {
        if c.is_empty()
            || !c.contains('-')
            || !c.chars().all(|ch| ch == '-' || ch == ':')
        {
            return None;
        }
        aligns.push(match (c.starts_with(':'), c.ends_with(':')) {
            (true, true) => Align::Center,
            (false, true) => Align::Right,
            _ => Align::Left,
        });
    }
    Some(aligns)
}

fn table_cell_width(cell: &str) -> usize {
    parse_inline(cell)
        .iter()
        .map(|s| UnicodeWidthStr::width(s.content.as_ref()))
        .sum::<usize>()
        .max(1)
}

fn table_cell_lines(cell: &str, width: usize, header: bool) -> Vec<Line<'static>> {
    let mut spans = parse_inline(cell);
    if header {
        let heading = theme_c().heading;
        for span in &mut spans {
            span.style = span.style.fg(heading).add_modifier(Modifier::BOLD);
        }
    }
    let mut rows: Vec<Line<'static>> = wrap_styled(&spans, width)
        .into_iter()
        .flat_map(|line| {
            let used: usize = line
                .spans
                .iter()
                .map(|s| UnicodeWidthStr::width(s.content.as_ref()))
                .sum();
            if width > 0 && used > width {
                hard_split_spans(line.spans, width)
            } else {
                vec![line]
            }
        })
        .collect();
    if rows.is_empty() {
        rows.push(Line::from(""));
    }
    rows
}

/// Column-aligned table with a styled header and rule. Columns shrink and
/// cells word-wrap to stay inside `width`.
fn render_table(rows: &[Vec<String>], aligns: &[Align], width: usize) -> Vec<Line<'static>> {
    let cols = aligns.len();
    if cols == 0 || rows.is_empty() {
        return Vec::new();
    }
    let cell = |r: usize, c: usize| -> &str {
        rows.get(r)
            .and_then(|row| row.get(c))
            .map(String::as_str)
            .unwrap_or("")
    };
    let mut natural = vec![1usize; cols];
    for r in 0..rows.len() {
        for (c, slot) in natural.iter_mut().enumerate() {
            *slot = (*slot).max(table_cell_width(cell(r, c)));
        }
    }
    let avail = width.saturating_sub(2 * (cols - 1)).max(cols);
    let mut widths = natural.clone();
    if widths.iter().sum::<usize>() > avail {
        let base = (avail / cols).max(1);
        for w in &mut widths {
            *w = (*w).min(base).max(1);
        }
        let mut leftover = avail.saturating_sub(widths.iter().sum());
        while leftover > 0 {
            let mut grew = false;
            for c in 0..cols {
                if leftover == 0 {
                    break;
                }
                if widths[c] < natural[c] {
                    widths[c] += 1;
                    leftover -= 1;
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
    }

    let render_row = |cells: &[Vec<Line<'static>>]| -> Vec<Line<'static>> {
        let height = cells.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let mut out = Vec::with_capacity(height);
        for line_idx in 0..height {
            let mut spans: Vec<Span<'static>> = Vec::new();
            for c in 0..cols {
                if c > 0 {
                    spans.push(Span::raw("  "));
                }
                let mut cell_spans: Vec<Span<'static>> = Vec::new();
                let mut used = 0usize;
                if let Some(line) = cells.get(c).and_then(|lines| lines.get(line_idx)) {
                    for span in &line.spans {
                        used += UnicodeWidthStr::width(span.content.as_ref());
                        cell_spans.push(span.clone());
                    }
                }
                let pad = widths[c].saturating_sub(used);
                let (left, right) = match aligns[c] {
                    Align::Left => (0, pad),
                    Align::Right => (pad, 0),
                    Align::Center => (pad / 2, pad - pad / 2),
                };
                if left > 0 {
                    spans.push(Span::raw(" ".repeat(left)));
                }
                spans.extend(cell_spans);
                if right > 0 {
                    spans.push(Span::raw(" ".repeat(right)));
                }
            }
            out.push(Line::from(spans));
        }
        out
    };

    let header_cells: Vec<Vec<Line<'static>>> = (0..cols)
        .map(|c| table_cell_lines(cell(0, c), widths[c], true))
        .collect();
    let mut out = render_row(&header_cells);
    let rule = widths
        .iter()
        .map(|w| "─".repeat(*w))
        .collect::<Vec<_>>()
        .join("──");
    out.push(Line::from(Span::styled(
        rule,
        Style::default().fg(rule_c()),
    )));
    for r in 1..rows.len() {
        let cells: Vec<Vec<Line<'static>>> = (0..cols)
            .map(|c| table_cell_lines(cell(r, c), widths[c], false))
            .collect();
        out.extend(render_row(&cells));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(lines: &[Line]) -> Vec<String> {
        lines
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.clone())
                    .collect::<Vec<_>>()
                    .join("")
            })
            .collect()
    }

    #[test]
    fn headers_use_theme_heading_and_bold() {
        let md = "# Title\nbody";
        let lines = render_markdown(md, 40);
        let texts = plain(&lines);
        assert!(texts.iter().any(|t| t == "Title"));
        let title = lines
            .iter()
            .find(|l| plain(std::slice::from_ref(l)) == ["Title"])
            .unwrap();
        assert_eq!(title.spans[0].style.fg, Some(theme_c().heading));
        assert!(title.spans[0].style.add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn code_blocks_get_separator_rules_and_padding() {
        let md = "```rust\nlet x = 1;\n```";
        let lines = render_markdown(md, 40);
        let texts = plain(&lines);
        assert_eq!(texts.len(), 3); // rule, code, rule
        assert!(texts[1].contains("let x = 1;"));
        assert!(texts[1].starts_with("  "));
    }

    #[test]
    fn inline_code_is_light_yellow() {
        let spans = parse_inline("run `cargo build` now");
        let code = spans
            .iter()
            .find(|s| s.content.contains("cargo build"))
            .unwrap();
        assert_eq!(code.style.fg, Some(code_fg()));
    }

    #[test]
    fn bold_spans_are_bold_white() {
        let spans = parse_inline("this is **important** stuff");
        let b = spans.iter().find(|s| s.content == "important").unwrap();
        assert!(b.style.add_modifier.contains(Modifier::BOLD));
        assert!(!b.style.add_modifier.contains(Modifier::ITALIC));
    }

    #[test]
    fn links_render_label_plus_dim_url() {
        let spans = parse_inline("see [docs](https://x.y)");
        let texts: Vec<String> = spans.iter().map(|s| s.content.to_string()).collect();
        assert!(texts.iter().any(|t| t == "docs"));
        assert!(texts.iter().any(|t| t.contains("https://x.y")));
    }

    #[test]
    fn bullets_become_dots() {
        let lines = render_markdown("- first item\n- second", 40);
        let texts = plain(&lines);
        assert!(texts[0].starts_with("• first item"));
        assert!(texts[1].starts_with("• second"));
    }

    #[test]
    fn styled_wrap_never_exceeds_width() {
        let spans = parse_inline(&"word ".repeat(60));
        let rows = wrap_styled(&spans, 20);
        for row in &rows {
            let total: usize = row
                .spans
                .iter()
                .map(|s| UnicodeWidthStr::width(s.content.as_ref()))
                .sum();
            assert!(total <= 20, "row width {total}");
        }
        assert!(rows.len() >= 5);
    }

    #[test]
    fn long_code_lines_hard_split() {
        let md = "```\nabcdefghij\n```";
        let lines = render_markdown(md, 6);
        let texts = plain(&lines);
        assert!(texts.len() >= 4); // rule + 2 wrapped + rule
    }

    #[test]
    fn tables_align_cells_and_style_the_header() {
        let md = "| Name | Count | Tag |\n|:---|---:|:---:|\n| alpha | 12 | x |\n| b | 3 | yz |";
        let lines = render_markdown(md, 40);
        let texts = plain(&lines);
        assert_eq!(texts.len(), 4, "one line per row at this width: {texts:#?}");
        assert_eq!(texts[0].trim_end(), "Name   Count  Tag");
        let header = lines[0]
            .spans
            .iter()
            .find(|s| s.content.contains("Name"))
            .unwrap();
        assert_eq!(header.style.fg, Some(theme_c().heading));
        assert!(header.style.add_modifier.contains(Modifier::BOLD));
        // Rule row matches total column width (5 + 2 + 5 + 2 + 3 = 17).
        assert!(texts[1].chars().all(|c| c == '─'));
        assert_eq!(UnicodeWidthStr::width(texts[1].as_str()), 17);
        assert_eq!(lines[1].spans[0].style.fg, Some(rule_c()));
        // Right-aligned numbers, centered tag.
        assert!(texts[2].starts_with("alpha"), "{:?}", texts[2]);
        assert!(texts[2].contains("   12"), "{:?}", texts[2]);
        assert!(texts[2].ends_with(" x "), "{:?}", texts[2]);
        assert!(texts[3].contains("    3"), "{:?}", texts[3]);
        assert!(texts[3].ends_with("yz "), "{:?}", texts[3]);
    }

    #[test]
    fn narrow_tables_wrap_cells_inside_the_width() {
        let md = "| Column A | Column B |\n|---|---|\n| averylongwordthatwraps | another long description |";
        let lines = render_markdown(md, 20);
        assert!(lines.len() >= 5, "cells must wrap onto extra rows: {lines:#?}");
        for line in &lines {
            let total: usize = line
                .spans
                .iter()
                .map(|s| UnicodeWidthStr::width(s.content.as_ref()))
                .sum();
            assert!(total <= 20, "line width {total}: {line:?}");
        }
        let texts = plain(&lines);
        assert!(texts[0].contains("Column"));
        assert!(texts.iter().any(|t| t.contains("another")), "{texts:#?}");
    }

    #[test]
    fn task_list_checkboxes_use_state_colors() {
        let lines = render_markdown("- [ ] todo\n- [x] done\n- [X] upper\n- plain", 40);
        let texts = plain(&lines);
        assert!(texts[0].starts_with("☐ todo"), "{:?}", texts[0]);
        assert!(texts[1].starts_with("☑ done"), "{:?}", texts[1]);
        assert!(texts[2].starts_with("☑ upper"), "{:?}", texts[2]);
        assert!(texts[3].starts_with("• plain"), "{:?}", texts[3]);
        assert_eq!(lines[0].spans[0].style.fg, Some(theme_c().gray));
        assert_eq!(lines[1].spans[0].style.fg, Some(theme_c().success));
    }
}
