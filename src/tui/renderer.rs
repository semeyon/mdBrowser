use crate::core::navigation::IndexedLink;
use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

/// Convert markdown into ratatui Lines, pre-wrapped at `width` columns.
///
/// Pre-wrapping (rather than relying on ratatui's Paragraph wrap) keeps
/// `link_line_map` indices aligned with physical terminal rows, so
/// scroll-to-selected and link highlighting are always correct.
pub fn markdown_to_lines(
    markdown: &str,
    links: &[IndexedLink],
    width: u16,
) -> (Vec<Line<'static>>, Vec<(usize, usize)>) {
    let parser = Parser::new(markdown);

    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut link_line_map: Vec<(usize, usize)> = Vec::new();
    let mut current_spans: Vec<Span<'static>> = Vec::new();

    let mut heading_level: Option<HeadingLevel> = None;
    let mut strong = false;
    let mut emphasis = false;
    let mut in_code_block = false;
    let mut list_indent: u32 = 0;

    // Link state
    let mut in_link: Option<usize> = None;
    let mut link_prefix_emitted = false;

    for event in parser {
        match event {
            // ── Block starts ─────────────────────────────────────────────────
            Event::Start(Tag::Heading { level, .. }) => {
                flush_line(&mut lines, &mut current_spans);
                heading_level = Some(level);
            }

            Event::Start(Tag::Paragraph) => {}

            Event::Start(Tag::CodeBlock(_)) => {
                flush_line(&mut lines, &mut current_spans);
                in_code_block = true;
            }

            Event::Start(Tag::List(_)) => {
                list_indent += 1;
            }

            Event::Start(Tag::Item) => {
                flush_line(&mut lines, &mut current_spans);
                let indent = "  ".repeat(list_indent.saturating_sub(1) as usize);
                current_spans.push(Span::raw(format!("{}• ", indent)));
            }

            Event::Start(Tag::BlockQuote(_)) => {
                flush_line(&mut lines, &mut current_spans);
                current_spans.push(Span::styled("▌ ", Style::default().fg(Color::DarkGray)));
            }

            Event::Start(Tag::Strong) => strong = true,
            Event::Start(Tag::Emphasis) => emphasis = true,

            // ── Link start ───────────────────────────────────────────────────
            Event::Start(Tag::Link { dest_url, .. }) => {
                let base = build_style(heading_level, strong, emphasis);
                let ls = link_style(base);
                let idx = links.iter().position(|l| l.url == dest_url.as_ref());
                if let Some(i) = idx {
                    link_line_map.push((i, lines.len()));
                    current_spans.push(Span::styled(format!("[{}] ", i + 1), ls));
                }
                in_link = idx;
                link_prefix_emitted = idx.is_some();
            }

            Event::Start(Tag::Image { .. }) => {}

            // ── Block ends ───────────────────────────────────────────────────
            Event::End(TagEnd::Heading(_)) => {
                flush_line(&mut lines, &mut current_spans);
                lines.push(Line::default());
                heading_level = None;
            }

            Event::End(TagEnd::Paragraph) => {
                flush_line(&mut lines, &mut current_spans);
                lines.push(Line::default());
            }

            Event::End(TagEnd::CodeBlock) => {
                flush_line(&mut lines, &mut current_spans);
                in_code_block = false;
            }

            Event::End(TagEnd::List(_)) => {
                list_indent = list_indent.saturating_sub(1);
                if list_indent == 0 {
                    lines.push(Line::default());
                }
            }

            Event::End(TagEnd::Item) => {
                flush_line(&mut lines, &mut current_spans);
            }

            Event::End(TagEnd::BlockQuote(_)) => {
                flush_line(&mut lines, &mut current_spans);
            }

            Event::End(TagEnd::Strong) => strong = false,
            Event::End(TagEnd::Emphasis) => emphasis = false,

            Event::End(TagEnd::Link) => {
                in_link = None;
                link_prefix_emitted = false;
            }
            Event::End(TagEnd::Image) => {}

            // ── Inline content ───────────────────────────────────────────────
            Event::Text(text) => {
                let text_str = text.to_string();

                if in_code_block {
                    let style = Style::default().fg(Color::Yellow);
                    for (i, part) in text_str.split('\n').enumerate() {
                        if i > 0 {
                            flush_line(&mut lines, &mut current_spans);
                        }
                        if !part.is_empty() {
                            current_spans.push(Span::styled(part.to_string(), style));
                        }
                    }
                } else if in_link.is_some() {
                    let base = build_style(heading_level, strong, emphasis);
                    if !link_prefix_emitted {
                        if let Some(idx) = in_link {
                            link_line_map.push((idx, lines.len()));
                        }
                        link_prefix_emitted = true;
                    }
                    current_spans.push(Span::styled(text_str, link_style(base)));
                } else {
                    let base = build_style(heading_level, strong, emphasis);
                    if !text_str.is_empty() {
                        current_spans.push(Span::styled(text_str, base));
                    }
                }
            }

            Event::Code(text) => {
                current_spans.push(Span::styled(
                    text.to_string(),
                    Style::default().fg(Color::Yellow),
                ));
            }

            Event::SoftBreak => {
                current_spans.push(Span::raw(" "));
            }

            Event::HardBreak => {
                flush_line(&mut lines, &mut current_spans);
            }

            Event::Rule => {
                flush_line(&mut lines, &mut current_spans);
                lines.push(Line::from(Span::styled(
                    "─".repeat(width.max(8) as usize),
                    Style::default().fg(Color::DarkGray),
                )));
            }

            _ => {}
        }
    }

    flush_line(&mut lines, &mut current_spans);

    // Post-process: word-wrap logical lines to terminal width so that
    // link_line_map indices always refer to physical terminal rows.
    wrap_lines(lines, link_line_map, width)
}

// ── Word-wrap post-processor ──────────────────────────────────────────────────

fn wrap_lines(
    lines: Vec<Line<'static>>,
    link_line_map: Vec<(usize, usize)>,
    width: u16,
) -> (Vec<Line<'static>>, Vec<(usize, usize)>) {
    if width < 8 {
        return (lines, link_line_map);
    }
    let w = width as usize;

    // logical_to_first_visual[i] = first visual row index for logical line i
    let mut logical_to_first_visual: Vec<usize> = Vec::with_capacity(lines.len());
    let mut visual_lines: Vec<Line<'static>> = Vec::new();

    for line in lines {
        logical_to_first_visual.push(visual_lines.len());
        visual_lines.extend(wrap_one_line(line, w));
    }

    let visual_map = link_line_map
        .into_iter()
        .map(|(link_idx, logical_idx)| {
            let visual_idx = logical_to_first_visual
                .get(logical_idx)
                .copied()
                .unwrap_or(0);
            (link_idx, visual_idx)
        })
        .collect();

    (visual_lines, visual_map)
}

/// Split a single ratatui `Line` into multiple visual lines of at most `width` chars,
/// breaking at word boundaries where possible.
fn wrap_one_line(line: Line<'static>, width: usize) -> Vec<Line<'static>> {
    let total_chars: usize = line.spans.iter().map(|s| s.content.chars().count()).sum();
    if total_chars == 0 || total_chars <= width {
        return vec![line];
    }

    // Flatten to (char, Style) pairs to make splitting across span boundaries trivial.
    let mut flat: Vec<(char, Style)> = Vec::with_capacity(total_chars);
    for span in &line.spans {
        let style = span.style;
        for ch in span.content.chars() {
            flat.push((ch, style));
        }
    }

    let mut result: Vec<Line<'static>> = Vec::new();
    let mut pos = 0;

    while pos < flat.len() {
        let end = (pos + width).min(flat.len());

        // Find the last space within [pos, end) so we can break cleanly.
        let break_at = if end == flat.len() {
            end
        } else {
            flat[pos..end]
                .iter()
                .enumerate()
                .rev()
                .find(|(_, (c, _))| *c == ' ')
                .map(|(i, _)| pos + i)
                .filter(|&i| i > pos) // don't break on the very first char
                .unwrap_or(end) // force-break if no space
        };

        result.push(Line::from(group_into_spans(&flat[pos..break_at])));

        // Skip the space we broke on.
        pos = break_at;
        if pos < flat.len() && flat[pos].0 == ' ' {
            pos += 1;
        }
    }

    if result.is_empty() {
        result.push(Line::default());
    }
    result
}

/// Re-assemble a flat `(char, Style)` slice into `Span`s, merging adjacent chars
/// that share the same style.
fn group_into_spans(flat: &[(char, Style)]) -> Vec<Span<'static>> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    if flat.is_empty() {
        return spans;
    }
    let mut start = 0;
    while start < flat.len() {
        let style = flat[start].1;
        let mut end = start + 1;
        while end < flat.len() && flat[end].1 == style {
            end += 1;
        }
        let text: String = flat[start..end].iter().map(|(c, _)| *c).collect();
        spans.push(Span::styled(text, style));
        start = end;
    }
    spans
}

// ── Style helpers ──────────────────────────────────────────────────────────────

fn flush_line(lines: &mut Vec<Line<'static>>, spans: &mut Vec<Span<'static>>) {
    if !spans.is_empty() {
        lines.push(Line::from(std::mem::take(spans)));
    }
}

fn build_style(heading: Option<HeadingLevel>, strong: bool, emphasis: bool) -> Style {
    if let Some(level) = heading {
        let base = Style::default().add_modifier(Modifier::BOLD);
        return match level {
            HeadingLevel::H1 => base.add_modifier(Modifier::UNDERLINED).fg(Color::White),
            HeadingLevel::H2 => base.fg(Color::White),
            _ => base.fg(Color::Gray),
        };
    }
    let mut s = Style::default();
    if strong {
        s = s.add_modifier(Modifier::BOLD);
    }
    if emphasis {
        s = s.add_modifier(Modifier::ITALIC);
    }
    s
}

fn link_style(base: Style) -> Style {
    base.fg(Color::Cyan).add_modifier(Modifier::UNDERLINED)
}
