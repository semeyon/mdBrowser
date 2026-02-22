use crate::tui::app::{App, AppMode};
use ratatui::layout::{Constraint, Direction, Layout, Margin, Rect, Size};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Padding};
use ratatui::Frame;
use tui_scrollview::{ScrollView, ScrollbarVisibility};

const SPINNER: &[char] = &['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

// Layout: minimal spacing so content is visible (border=1 each side, padding=1 each side).
const LAYOUT_MARGIN: u16 = 1;
const BLOCK_GAP: u16 = 1;
const BLOCK_PADDING: u16 = 1;

/// Derive a display title from current page markdown (first "# " or "title: " line).
fn page_title_from_markdown(markdown: &str) -> Option<String> {
    for line in markdown.lines() {
        let t = line.trim();
        if t.starts_with("title:") {
            return Some(t.trim_start_matches("title:").trim().to_string());
        }
        if t.starts_with("# ") {
            return Some(t.trim_start_matches("# ").trim().to_string());
        }
    }
    None
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    let inner = area.inner(Margin::new(LAYOUT_MARGIN, LAYOUT_MARGIN));

    // Three blocks with gaps. Title/bottom: border(2) + padding(2) + 2 lines = 6 rows each.
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(6),
            Constraint::Length(BLOCK_GAP),
            Constraint::Min(6),
            Constraint::Length(BLOCK_GAP),
            Constraint::Length(6),
        ])
        .split(inner);

    let title_chunk = chunks[0];
    let content_chunk = chunks[2];
    let bottom_chunk = chunks[4];

    let block_padding = Padding::uniform(BLOCK_PADDING);
    let border_style = Style::default().fg(Color::DarkGray);

    // ── 1. Page title block: URL + title (if exists) ───────────────────────────
    let title_block = Block::default()
        .borders(Borders::ALL)
        .border_style(border_style)
        .padding(block_padding)
        .title(" Page ");
    let title_inner = title_block.inner(title_chunk);
    f.render_widget(title_block, title_chunk);

    let (url_line, title_opt) = match app.mode {
        AppMode::Loading => (
            Line::from(vec![
                Span::styled(
                    format!(" {} ", SPINNER[app.tick_count % SPINNER.len()]),
                    Style::default().fg(Color::Yellow),
                ),
                Span::styled(
                    app.loading_url.as_str(),
                    Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                ),
            ]),
            None,
        ),
        _ => {
            let url = app.current_url().unwrap_or_default();
            let source = app
                .history
                .current()
                .map(|e| format!("  [{}]", e.source))
                .unwrap_or_default();
            let line = if url.is_empty() {
                Line::from(Span::styled(
                    "mdBrowser — press 'o' to open URL or search",
                    Style::default().fg(Color::DarkGray),
                ))
            } else {
                Line::from(vec![
                    Span::styled(url, Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                    Span::styled(source, Style::default().fg(Color::Gray)),
                ])
            };
            let title_opt = app
                .history
                .current()
                .and_then(|e| page_title_from_markdown(&e.markdown));
            (line, title_opt)
        }
    };

    let mut title_lines = vec![url_line];
    if let Some(t) = title_opt {
        if !t.is_empty() {
            title_lines.push(Line::from(Span::styled(
                t,
                Style::default().fg(Color::White).add_modifier(Modifier::ITALIC),
            )));
        }
    }
    f.render_widget(Paragraph::new(title_lines), title_inner);

    // ── 2. Content block: ScrollView with scrollbar ────────────────────────────
    let content_block = Block::default()
        .borders(Borders::ALL)
        .border_style(border_style)
        .padding(block_padding)
        .title(" Content ");
    let content_inner = content_block.inner(content_chunk);
    f.render_widget(content_block, content_chunk);

    app.content_height = content_inner.height;
    app.content_region_y = content_inner.y;

    let display_lines = build_display_lines(app);
    let content_height = display_lines.len().min(u16::MAX as usize) as u16;
    let content_width = content_inner.width;
    let mut scroll_view = ScrollView::new(Size::new(content_width, content_height))
        .vertical_scrollbar_visibility(ScrollbarVisibility::Automatic)
        .horizontal_scrollbar_visibility(ScrollbarVisibility::Never);
    let content_rect = Rect::new(0, 0, content_width, content_height);
    scroll_view.render_widget(Paragraph::new(display_lines), content_rect);
    f.render_stateful_widget(scroll_view, content_inner, &mut app.scroll_view_state);

    // ── 3. Bottom block: input + hotkey help ───────────────────────────────────
    let bottom_block = Block::default()
        .borders(Borders::ALL)
        .border_style(border_style)
        .padding(block_padding)
        .title(" Input & Help ");
    let bottom_inner = bottom_block.inner(bottom_chunk);
    f.render_widget(bottom_block, bottom_chunk);

    // Input line (URL bar or prompt)
    let url_line = match app.mode {
        AppMode::Browsing => {
            let url = app.current_url().unwrap_or_default();
            if url.is_empty() {
                Line::from(Span::styled(
                    "  (no page)  Press 'o' to open a URL or search phrase",
                    Style::default().fg(Color::DarkGray),
                ))
            } else {
                Line::from(vec![
                    Span::styled(" URL: ", Style::default().fg(Color::DarkGray)),
                    Span::styled(url, Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                ])
            }
        }
        AppMode::Loading => Line::from(vec![
            Span::styled(" Loading: ", Style::default().fg(Color::Yellow)),
            Span::styled(
                app.loading_url.as_str(),
                Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
            ),
        ]),
        AppMode::AddressBar => Line::from(vec![
            Span::styled(" > ", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
            Span::styled(app.input_buf.as_str(), Style::default().fg(Color::White)),
        ]),
    };

    // Hints line
    let hints_line = match app.mode {
        AppMode::Loading => Line::from(vec![
            Span::styled(
                app.status_msg.as_str().trim(),
                Style::default().fg(Color::Yellow),
            ),
            Span::styled("   Esc: cancel", Style::default().fg(Color::DarkGray)),
        ]),
        AppMode::AddressBar => Line::from(Span::styled(
            " Enter: open   Esc: cancel",
            Style::default().fg(Color::DarkGray),
        )),
        AppMode::Browsing => Line::from(Span::styled(
            if app.status_msg.is_empty() {
                " o:open  b:back  r:reload  Tab:next-link  Enter:follow  j/k:scroll  q:quit"
            } else {
                app.status_msg.trim()
            },
            Style::default().fg(Color::DarkGray),
        )),
    };

    let bottom_paragraph = Paragraph::new(vec![url_line, hints_line]);
    f.render_widget(bottom_paragraph, bottom_inner);

    // Hardware cursor (address bar)
    if app.mode == AppMode::AddressBar {
        let x = bottom_inner.x + 3 + app.input_buf.chars().count() as u16;
        let y = bottom_inner.y;
        f.set_cursor_position((x, y));
    }
}

fn build_display_lines(app: &App) -> Vec<Line<'static>> {
    let sel = app.selected_link;

    app.lines
        .iter()
        .enumerate()
        .map(|(line_idx, line)| {
            let highlighted = sel.is_some_and(|s| {
                app.link_line_map
                    .get(s)
                    .is_some_and(|&(_, li)| li == line_idx)
            });

            if highlighted {
                Line::from(
                    line.spans
                        .iter()
                        .map(|span| {
                            Span::styled(
                                span.content.clone(),
                                span.style
                                    .bg(Color::Cyan)
                                    .fg(Color::Black)
                                    .add_modifier(Modifier::BOLD),
                            )
                        })
                        .collect::<Vec<_>>(),
                )
            } else {
                line.clone()
            }
        })
        .collect()
}
