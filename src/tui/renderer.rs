use crate::core::navigation::IndexedLink;
use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

/// Convert markdown into ratatui Lines.
///
/// `links` is the IndexedLink list from `extract_and_rewrite`. The function
/// uses it to resolve link indices from URLs so it can emit `[N] title` in
/// cyan+underline for every link.
///
/// Pass the **original** (non-rewritten) markdown — links are handled
/// directly via pulldown-cmark Tag::Link events, so the string-replacement
/// rewrite step is not needed for rendering.
///
/// Returns (lines, link_line_map) where link_line_map entries are
/// (link_idx_0based, line_idx).
pub fn markdown_to_lines(
    markdown: &str,
    links: &[IndexedLink],
    _width: u16,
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

    // Link state: set to Some(link_idx_0based) while inside a Tag::Link node
    let mut in_link: Option<usize> = None;
    // Track whether the [N] prefix has been emitted for the current link
    // (a link can contain multiple Text events)
    let mut link_prefix_emitted = false;

    for event in parser {
        match event {
            // ── Block starts ──────────────────────────────────────────────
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

            // ── Link start: emit [N] prefix ───────────────────────────────
            Event::Start(Tag::Link { dest_url, .. }) => {
                let base = build_style(heading_level, strong, emphasis);
                let ls = link_style(base);
                // Look up index by URL (same pulldown-cmark encoding used in extract_and_rewrite)
                let idx = links.iter().position(|l| l.url == dest_url.as_ref());
                if let Some(i) = idx {
                    link_line_map.push((i, lines.len()));
                    current_spans.push(Span::styled(format!("[{}] ", i + 1), ls));
                }
                in_link = idx;
                link_prefix_emitted = idx.is_some();
            }

            Event::Start(Tag::Image { .. }) => {}

            // ── Block ends ────────────────────────────────────────────────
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

            // ── Inline content ────────────────────────────────────────────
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
                    // Text inside a link node — style as cyan+underline
                    let base = build_style(heading_level, strong, emphasis);
                    // If [N] was already emitted, also record this line position
                    // (handles multi-event link titles)
                    if !link_prefix_emitted {
                        if let Some(idx) = in_link {
                            link_line_map.push((idx, lines.len()));
                        }
                        link_prefix_emitted = true;
                    }
                    current_spans.push(Span::styled(text_str, link_style(base)));
                } else {
                    let base = build_style(heading_level, strong, emphasis);
                    let line_idx = lines.len();
                    push_text_spans(&text_str, base, line_idx, &mut current_spans);
                }
            }

            Event::Code(text) => {
                let style = Style::default().fg(Color::Yellow);
                current_spans.push(Span::styled(text.to_string(), style));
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
                    "─".repeat(60),
                    Style::default().fg(Color::DarkGray),
                )));
            }

            _ => {}
        }
    }

    flush_line(&mut lines, &mut current_spans);

    (lines, link_line_map)
}

// ── helpers ───────────────────────────────────────────────────────────────────

fn flush_line(lines: &mut Vec<Line<'static>>, spans: &mut Vec<Span<'static>>) {
    if !spans.is_empty() {
        lines.push(Line::from(std::mem::take(spans)));
    }
}

fn build_style(heading: Option<HeadingLevel>, strong: bool, emphasis: bool) -> Style {
    if let Some(level) = heading {
        let base = Style::default().add_modifier(Modifier::BOLD);
        return match level {
            HeadingLevel::H1 => base
                .add_modifier(Modifier::UNDERLINED)
                .fg(Color::White),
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

/// Emit styled spans for plain text (outside of any link node).
/// No link detection needed here since links are handled via Tag::Link events.
fn push_text_spans(
    text: &str,
    base: Style,
    _line_idx: usize,
    spans: &mut Vec<Span<'static>>,
) {
    if !text.is_empty() {
        spans.push(Span::styled(text.to_string(), base));
    }
}
