use crate::tui::app::{App, AppMode};
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

const SPINNER: &[char] = &['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // header
            Constraint::Min(0),    // content
            Constraint::Length(1), // status
        ])
        .split(area);

    let header_area = chunks[0];
    let content_area = chunks[1];
    let status_area = chunks[2];

    // Keep content_height in sync so scroll / link nav work correctly
    app.content_height = content_area.height;

    // ── Header ────────────────────────────────────────────────────────────────
    let header_line = match app.history.current() {
        Some(entry) => Line::from(vec![
            Span::raw(" "),
            Span::styled(
                entry.url.clone(),
                Style::default()
                    .fg(Color::Blue)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("  [{}]", entry.source),
                Style::default().fg(Color::DarkGray),
            ),
        ]),
        None => Line::from(Span::styled(
            " cbrowser",
            Style::default()
                .fg(Color::Blue)
                .add_modifier(Modifier::BOLD),
        )),
    };
    f.render_widget(Paragraph::new(header_line), header_area);

    // ── Content ───────────────────────────────────────────────────────────────
    let display_lines = build_display_lines(app);
    let content_widget = Paragraph::new(display_lines).scroll((app.scroll_offset, 0));
    f.render_widget(content_widget, content_area);

    // ── Status bar ────────────────────────────────────────────────────────────
    let status_line = match app.mode {
        AppMode::Browsing => {
            let text = if app.status_msg.is_empty() {
                " o:open  b:back  r:reload  Tab:link  Enter:follow  q:quit".to_string()
            } else {
                format!(" {}", app.status_msg)
            };
            Line::from(Span::styled(text, Style::default().fg(Color::DarkGray)))
        }
        AppMode::Loading => {
            let spinner = SPINNER[app.tick_count % SPINNER.len()];
            let msg = if app.status_msg.is_empty() {
                "Loading…".to_string()
            } else {
                app.status_msg.clone()
            };
            Line::from(vec![
                Span::styled(
                    format!(" {} ", spinner),
                    Style::default().fg(Color::Yellow),
                ),
                Span::styled(
                    msg,
                    Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    "   Esc to cancel",
                    Style::default().fg(Color::DarkGray),
                ),
            ])
        }
        AppMode::AddressBar => Line::from(Span::styled(
            format!(" Open: {}_", app.input_buf),
            Style::default().fg(Color::White),
        )),
    };
    f.render_widget(Paragraph::new(status_line), status_area);

    // ── Cursor (address bar) ──────────────────────────────────────────────────
    if app.mode == AppMode::AddressBar {
        let x = status_area.x + 8 + app.input_buf.len() as u16;
        let y = status_area.y;
        f.set_cursor_position((x, y));
    }
}

fn build_display_lines(app: &App) -> Vec<Line<'static>> {
    let sel = app.selected_link;

    app.lines
        .iter()
        .enumerate()
        .map(|(line_idx, line)| {
            let highlighted = sel.map_or(false, |s| {
                app.link_line_map
                    .get(s)
                    .map_or(false, |&(_, li)| li == line_idx)
            });

            if highlighted {
                let spans: Vec<Span<'static>> = line
                    .spans
                    .iter()
                    .map(|span| {
                        Span::styled(
                            span.content.clone(),
                            span.style
                                .bg(Color::DarkGray)
                                .fg(Color::White)
                                .add_modifier(Modifier::BOLD),
                        )
                    })
                    .collect();
                Line::from(spans)
            } else {
                line.clone()
            }
        })
        .collect()
}
