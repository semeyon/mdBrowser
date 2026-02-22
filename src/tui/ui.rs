use crate::tui::app::{App, AppMode};
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

const SPINNER: &[char] = &['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

/// URL bar background — a subtle dark strip like a browser address bar.
const URL_BAR_BG: Color = Color::DarkGray;

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();

    // Layout: content takes all space; url-bar and hints are pinned to the bottom.
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(0),    // content
            Constraint::Length(1), // url / address bar
            Constraint::Length(1), // hints / loading status
        ])
        .split(area);

    let content_area = chunks[0];
    let url_area = chunks[1];
    let hints_area = chunks[2];

    // Keep content_height in sync (visual rows, matches pre-wrapped lines).
    app.content_height = content_area.height;

    // ── Content ───────────────────────────────────────────────────────────────
    // Lines are already word-wrapped in the renderer, so no Paragraph wrap needed.
    let display_lines = build_display_lines(app);
    f.render_widget(
        Paragraph::new(display_lines).scroll((app.scroll_offset, 0)),
        content_area,
    );

    // ── URL / address bar ─────────────────────────────────────────────────────
    let bar_style = Style::default().bg(URL_BAR_BG);

    let url_line = match app.mode {
        AppMode::Browsing => {
            let url = app.current_url().unwrap_or_default();
            let source = app
                .history
                .current()
                .map(|e| format!("  [{}] ", e.source))
                .unwrap_or_default();
            if url.is_empty() {
                Line::from(Span::styled(
                    "  mdBrowser — press 'o' to open a URL or search phrase",
                    bar_style.fg(Color::DarkGray),
                ))
            } else {
                Line::from(vec![
                    Span::styled(" ", bar_style),
                    Span::styled(url, bar_style.fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                    Span::styled(source, bar_style.fg(Color::Gray)),
                ])
            }
        }

        AppMode::Loading => {
            let spinner = SPINNER[app.tick_count % SPINNER.len()];
            Line::from(vec![
                Span::styled(
                    format!(" {} ", spinner),
                    bar_style.fg(Color::Yellow),
                ),
                Span::styled(
                    app.loading_url.clone(),
                    bar_style.fg(Color::Yellow).add_modifier(Modifier::BOLD),
                ),
            ])
        }

        AppMode::AddressBar => Line::from(vec![
            Span::styled(" > ", bar_style.fg(Color::Green).add_modifier(Modifier::BOLD)),
            Span::styled(app.input_buf.clone(), bar_style.fg(Color::White)),
        ]),
    };

    f.render_widget(Paragraph::new(url_line).style(bar_style), url_area);

    // ── Hints / status bar ────────────────────────────────────────────────────
    let hints_line = match app.mode {
        AppMode::Loading => {
            let msg = if app.status_msg.is_empty() {
                "Loading…".to_string()
            } else {
                app.status_msg.clone()
            };
            Line::from(vec![
                Span::styled(format!(" {}", msg), Style::default().fg(Color::Yellow)),
                Span::styled(
                    "   Esc to cancel",
                    Style::default().fg(Color::DarkGray),
                ),
            ])
        }

        AppMode::AddressBar => Line::from(Span::styled(
            "  Enter: open   Esc: cancel",
            Style::default().fg(Color::DarkGray),
        )),

        AppMode::Browsing => {
            let text = if !app.status_msg.is_empty() {
                format!(" {}", app.status_msg)
            } else {
                " o:open  b:back  r:reload  Tab:next-link  Enter:follow  j/k:scroll  q:quit"
                    .to_string()
            };
            Line::from(Span::styled(text, Style::default().fg(Color::DarkGray)))
        }
    };

    f.render_widget(Paragraph::new(hints_line), hints_area);

    // ── Hardware cursor (address bar) ─────────────────────────────────────────
    if app.mode == AppMode::AddressBar {
        // " > " is 3 chars; cursor goes right after the typed text.
        let x = url_area.x + 3 + app.input_buf.chars().count() as u16;
        f.set_cursor_position((x, url_area.y));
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
