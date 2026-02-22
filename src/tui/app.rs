use crate::core::navigation::{HistoryEntry, NavHistory};
use crate::core::renderer::extract_and_rewrite;
use crate::core::resolver::{
    classify_input, host_key, resolve, ContentSource, InputKind, ResolvedContent, StatusTx,
};
use crate::error::AppError;
use crate::search::tavily;
use crate::tui::events::TuiEvent;
use crate::tui::renderer::markdown_to_lines;
use crate::tui::ui;
use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::Position;
use ratatui::text::Line;
use ratatui::Terminal;
use tui_scrollview::ScrollViewState;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    Browsing,
    AddressBar,
    Loading,
}

pub struct App {
    pub mode: AppMode,
    pub history: NavHistory,
    pub lines: Vec<Line<'static>>,
    /// (link_idx_0based, visual_row_idx) — indices are into pre-wrapped lines.
    pub link_line_map: Vec<(usize, usize)>,
    pub selected_link: Option<usize>,
    pub scroll_view_state: ScrollViewState,
    pub content_height: u16,
    /// Terminal row where the content area starts (for mouse hit-test).
    pub content_region_y: u16,
    pub tick_count: usize,
    pub status_msg: String,
    pub input_buf: String,
    /// URL (or search query) currently being loaded — shown in the url bar.
    pub loading_url: String,
    pub event_tx: mpsc::UnboundedSender<TuiEvent>,
    pub cancel_token: Option<CancellationToken>,
    pub client: reqwest::Client,
    pub tavily_key: String,
    pub terminal_width: u16,
    is_reload: bool,
    /// Monotonically increasing counter. Each start_load bumps it; tasks drop
    /// their result if their captured generation is no longer current.
    load_gen: Arc<AtomicU64>,
    /// Per-host content source that worked this session (avoids re-probing on same-host nav).
    host_source_cache: HashMap<String, ContentSource>,
}

impl App {
    pub fn new(
        event_tx: mpsc::UnboundedSender<TuiEvent>,
        client: reqwest::Client,
        tavily_key: String,
    ) -> Self {
        let (w, h) = crossterm::terminal::size().unwrap_or((80, 24));
        App {
            mode: AppMode::Browsing,
            history: NavHistory::new(),
            lines: Vec::new(),
            link_line_map: Vec::new(),
            selected_link: None,
            scroll_view_state: ScrollViewState::default(),
            content_height: h.saturating_sub(2),
            content_region_y: 0,
            tick_count: 0,
            status_msg: String::new(),
            input_buf: String::new(),
            loading_url: String::new(),
            event_tx,
            cancel_token: None,
            client,
            tavily_key,
            terminal_width: w,
            is_reload: false,
            load_gen: Arc::new(AtomicU64::new(0)),
            host_source_cache: HashMap::new(),
        }
    }

    /// Kick off an async load for `input` (URL or search phrase).
    pub fn start_load(&mut self, input: String) {
        if let Some(tok) = self.cancel_token.take() {
            tok.cancel();
        }
        let cancel = CancellationToken::new();
        self.cancel_token = Some(cancel.clone());
        self.mode = AppMode::Loading;
        self.loading_url = input.clone();
        self.status_msg = String::new();

        // Bump generation so stale results from previous loads are discarded.
        let gen = self.load_gen.fetch_add(1, Ordering::Relaxed) + 1;
        let load_gen = self.load_gen.clone();

        let tx = self.event_tx.clone();
        let client = self.client.clone();
        let tv_key = self.tavily_key.clone();
        let host_hint = match classify_input(&input) {
            InputKind::Url(ref u) => host_key(u).and_then(|k| self.host_source_cache.get(&k).cloned()),
            InputKind::SearchQuery(_) => None,
        };

        // Relay status strings from the resolver into TuiEvent::Status.
        let (status_tx, mut status_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let tx_relay = tx.clone();
        tokio::spawn(async move {
            while let Some(msg) = status_rx.recv().await {
                let _ = tx_relay.send(TuiEvent::Status(msg));
            }
        });

        tokio::spawn(async move {
            let result = load_url(input, client, tv_key, cancel, status_tx, host_hint).await;
            // Discard result if a newer load has already started.
            if load_gen.load(Ordering::Relaxed) == gen {
                let _ = tx.send(TuiEvent::Loaded(result));
            }
        });
    }

    /// Process a completed load result.
    pub fn handle_loaded(&mut self, result: Result<ResolvedContent, AppError>) {
        self.cancel_token = None;
        self.loading_url = String::new();

        match result {
            Ok(resolved) => {
                // Remember which source worked for this host (skip for search).
                if let Some(key) = host_key(&resolved.url) {
                    self.host_source_cache.insert(key, resolved.source.clone());
                }

                let (links, _) = extract_and_rewrite(&resolved.markdown);
                let (lines, link_line_map) =
                    markdown_to_lines(&resolved.markdown, &links, self.terminal_width);

                self.lines = lines;
                self.link_line_map = link_line_map;
                self.selected_link = None;
                self.scroll_view_state.scroll_to_top();
                self.status_msg = String::new();

                let entry = HistoryEntry {
                    url: resolved.url,
                    markdown: resolved.markdown,
                    links,
                    source: resolved.source.label().to_string(),
                };

                if self.is_reload {
                    self.history.replace_current(entry);
                    self.is_reload = false;
                } else {
                    self.history.push(entry);
                }

                self.mode = AppMode::Browsing;
            }
            Err(e) => {
                self.status_msg = format!("Error: {}", e);
                self.mode = AppMode::Browsing;
            }
        }
    }

    /// Re-render the current page at the new terminal width.
    pub fn rerender(&mut self, width: u16) {
        self.terminal_width = width;
        let data = self
            .history
            .current()
            .map(|e| (e.markdown.clone(), e.links.clone()));
        if let Some((markdown, links)) = data {
            let (lines, link_line_map) = markdown_to_lines(&markdown, &links, width);
            self.lines = lines;
            self.link_line_map = link_line_map;
        }
    }

    /// Key handler — returns `true` when the caller should quit.
    pub fn handle_key(&mut self, key: KeyEvent) -> bool {
        match self.mode {
            AppMode::Browsing => self.handle_key_browsing(key),
            AppMode::AddressBar => self.handle_key_address_bar(key),
            AppMode::Loading => self.handle_key_loading(key),
        }
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent) {
        if self.mode != AppMode::Browsing {
            return;
        }
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let y = self.content_region_y;
                if mouse.row < y || mouse.row >= y + self.content_height {
                    return;
                }
                let content_row = mouse.row.saturating_sub(y);
                let line_idx = self.scroll_view_state.offset().y as usize + content_row as usize;
                if let Some(map_idx) = self
                    .link_line_map
                    .iter()
                    .position(|&(_, li)| li == line_idx)
                {
                    self.selected_link = Some(map_idx);
                    self.follow_selected_link();
                }
            }
            MouseEventKind::ScrollUp => self.scroll(-3),
            MouseEventKind::ScrollDown => self.scroll(3),
            _ => {}
        }
    }

    fn handle_key_browsing(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => return true,
            KeyCode::Char('o') => {
                self.mode = AppMode::AddressBar;
                self.input_buf.clear();
            }
            KeyCode::Char('b') => self.do_back(),
            KeyCode::Char('r') => {
                if let Some(url) = self.current_url() {
                    self.is_reload = true;
                    self.start_load(url);
                }
            }
            KeyCode::Tab => self.next_link(),
            KeyCode::BackTab => self.prev_link(),
            KeyCode::Enter => self.follow_selected_link(),
            KeyCode::Up | KeyCode::Char('k') => self.scroll(-1),
            KeyCode::Down | KeyCode::Char('j') => self.scroll(1),
            KeyCode::PageUp => self.scroll(-(self.content_height.saturating_sub(1) as i32)),
            KeyCode::PageDown => self.scroll(self.content_height.saturating_sub(1) as i32),
            _ => {}
        }
        false
    }

    fn handle_key_address_bar(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc => self.mode = AppMode::Browsing,
            KeyCode::Enter => {
                let input = std::mem::take(&mut self.input_buf);
                if !input.is_empty() {
                    self.start_load(input);
                } else {
                    self.mode = AppMode::Browsing;
                }
            }
            KeyCode::Char(c) => self.input_buf.push(c),
            KeyCode::Backspace => {
                self.input_buf.pop();
            }
            _ => {}
        }
        false
    }

    fn handle_key_loading(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                if let Some(tok) = self.cancel_token.take() {
                    tok.cancel();
                }
                self.mode = AppMode::Browsing;
                self.status_msg = "Cancelled.".to_string();
            }
            _ => {}
        }
        false
    }

    // ── navigation helpers ─────────────────────────────────────────────────────

    fn next_link(&mut self) {
        if self.link_line_map.is_empty() {
            return;
        }
        self.selected_link = Some(match self.selected_link {
            None => 0,
            Some(i) => (i + 1) % self.link_line_map.len(),
        });
        self.scroll_to_selected();
    }

    fn prev_link(&mut self) {
        if self.link_line_map.is_empty() {
            return;
        }
        let last = self.link_line_map.len() - 1;
        self.selected_link = Some(match self.selected_link {
            None => last,
            Some(0) => last,
            Some(i) => i - 1,
        });
        self.scroll_to_selected();
    }

    fn scroll_to_selected(&mut self) {
        if let Some(sel) = self.selected_link {
            if let Some(&(_, line_idx)) = self.link_line_map.get(sel) {
                let line_idx = line_idx as u16;
                let y = self.scroll_view_state.offset().y;
                if line_idx < y {
                    self.scroll_view_state.set_offset(Position::new(0, line_idx));
                } else if line_idx >= y + self.content_height {
                    self.scroll_view_state.set_offset(Position::new(
                        0,
                        line_idx.saturating_sub(self.content_height / 2),
                    ));
                }
            }
        }
    }

    fn scroll(&mut self, delta: i32) {
        let max = self
            .lines
            .len()
            .saturating_sub(self.content_height as usize)
            .min(u16::MAX as usize) as u16;
        let y = self.scroll_view_state.offset().y;
        let new_y = if delta < 0 {
            y.saturating_sub((-delta) as u16)
        } else {
            (y as u32 + delta as u32).min(max as u32) as u16
        };
        self.scroll_view_state.set_offset(Position::new(0, new_y));
    }

    fn do_back(&mut self) {
        let prev_url = self.history.current().map(|e| e.url.clone());
        let after = self
            .history
            .back()
            .map(|e| (e.markdown.clone(), e.links.clone()));
        let after_url = self.history.current().map(|e| e.url.clone());

        if prev_url == after_url {
            self.status_msg = "Already at beginning of history.".to_string();
            return;
        }

        if let Some((markdown, links)) = after {
            let w = self.terminal_width;
            let (lines, link_line_map) = markdown_to_lines(&markdown, &links, w);
            self.lines = lines;
            self.link_line_map = link_line_map;
            self.selected_link = None;
            self.scroll_view_state.scroll_to_top();
            self.status_msg = String::new();
        }
    }

    fn follow_selected_link(&mut self) {
        let sel = match self.selected_link {
            Some(s) => s,
            None => return,
        };
        if sel >= self.link_line_map.len() {
            return;
        }
        let (link_idx, _) = self.link_line_map[sel];

        let url_opt: Option<String> = self.history.current().and_then(|e| {
            e.links.get(link_idx).map(|l| {
                crate::core::resolver::resolve_link(&e.url, &l.url)
                    .unwrap_or_else(|| l.url.clone())
            })
        });

        if let Some(url) = url_opt {
            self.start_load(url);
        }
    }

    pub fn current_url(&self) -> Option<String> {
        self.history.current().map(|e| e.url.clone())
    }
}

// ── async load task ────────────────────────────────────────────────────────────

async fn load_url(
    input: String,
    client: reqwest::Client,
    tavily_key: String,
    _cancel: CancellationToken,
    stx: StatusTx,
    host_hint: Option<ContentSource>,
) -> Result<ResolvedContent, AppError> {
    match classify_input(&input) {
        InputKind::Url(u) => {
            resolve(&u, &client, &stx, &tavily_key, host_hint).await
        }
        InputKind::SearchQuery(q) => {
            let results = tavily::search(&client, &tavily_key, &q, 10).await?;
            let markdown = build_search_markdown(&q, &results);
            Ok(ResolvedContent {
                url: format!("search:{}", q),
                markdown,
                source: ContentSource::Search,
            })
        }
    }
}

fn build_search_markdown(query: &str, results: &[tavily::SearchResult]) -> String {
    let mut md = format!("# Search: {}\n\n", query);
    for (i, r) in results.iter().enumerate() {
        md.push_str(&format!("## {}. [{}]({})\n", i + 1, r.title, r.url));
        md.push_str(&format!("{}\n\n", r.url));
        if !r.snippet.is_empty() {
            md.push_str(&format!("{}\n\n", r.snippet));
        }
        if let Some(date) = &r.date {
            md.push_str(&format!("*{}*  ", date));
        }
        if r.score > 0.0 {
            md.push_str(&format!("*score: {:.2}*\n\n", r.score));
        }
        md.push_str("---\n\n");
    }
    md
}

// ── TerminalGuard ──────────────────────────────────────────────────────────────

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = crossterm::terminal::disable_raw_mode();
        let _ = crossterm::execute!(
            std::io::stdout(),
            crossterm::event::DisableMouseCapture,
            crossterm::terminal::LeaveAlternateScreen
        );
    }
}

// ── public entry point ─────────────────────────────────────────────────────────

pub async fn run(
    initial_url: Option<String>,
    client: reqwest::Client,
    tavily_key: String,
) -> Result<(), AppError> {
    crossterm::terminal::enable_raw_mode()?;
    crossterm::execute!(
        std::io::stdout(),
        crossterm::terminal::EnterAlternateScreen,
        crossterm::event::EnableMouseCapture
    )?;
    let _guard = TerminalGuard;

    let backend = CrosstermBackend::new(std::io::stdout());
    let mut terminal = Terminal::new(backend)?;

    let (event_tx, mut event_rx) = mpsc::unbounded_channel::<TuiEvent>();

    let tx_clone = event_tx.clone();
    tokio::spawn(crate::tui::events::event_task(tx_clone));

    let mut app = App::new(event_tx, client, tavily_key);

    if let Some(url) = initial_url {
        app.start_load(url);
    }

    loop {
        terminal.draw(|f| ui::draw(f, &mut app))?;

        match event_rx.recv().await {
            Some(TuiEvent::Tick) => {
                app.tick_count = app.tick_count.wrapping_add(1);
            }
            Some(TuiEvent::Key(key)) => {
                if app.handle_key(key) {
                    break;
                }
            }
            Some(TuiEvent::Mouse(mouse)) => {
                app.handle_mouse(mouse);
            }
            Some(TuiEvent::Resize(w, h)) => {
                let _ = h;
                app.rerender(w);
            }
            Some(TuiEvent::Status(msg)) => {
                app.status_msg = msg;
            }
            Some(TuiEvent::Loaded(result)) => {
                app.handle_loaded(result);
            }
            None => break,
        }
    }

    Ok(())
}
