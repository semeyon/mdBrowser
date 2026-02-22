# cbrowser

Console-first, keyboard-driven terminal browser. Renders Markdown natively; converts HTML-only sites locally via htmd.

## Requirements

- Rust 1.75+ (`rustup` recommended)
- `TAVILY_API_KEY` — for phrase search and HTML extraction ([tavily.com](https://tavily.com))

## Build

```sh
cargo build --release
```

Binary will be at `target/release/cbrowser`. Optionally install to PATH:

```sh
cp target/release/cbrowser /usr/local/bin/cbrowser
```

## Environment Variables

```sh
export TAVILY_API_KEY=tvly-...   # required
```

## Usage

```sh
# Launch TUI (empty start)
cbrowser

# Open a URL directly (bare domain or full URL)
cbrowser open modelcontextprotocol.io
cbrowser open https://github.com/tokio-rs/tokio

# Search by phrase (uses Tavily)
cbrowser open "rust async runtime comparison"

# Debug: fetch a URL, convert HTML → Markdown, save to file
cbrowser dump news.ycombinator.com
cbrowser dump news.ycombinator.com --output hn.md
```

## Keybindings

| Key | Action |
|---|---|
| `o` | Open address bar (type URL or search phrase, `Enter` to go) |
| `b` | Go back |
| `r` | Reload current page |
| `Tab` | Select next link |
| `Shift-Tab` | Select previous link |
| `Enter` | Follow selected link |
| `↑` / `k` | Scroll up |
| `↓` / `j` | Scroll down |
| `PageUp` / `PageDown` | Scroll by page |
| `Esc` / `q` | Quit (or cancel load while loading) |

Mouse is also supported: click links, scroll wheel to scroll.

## Content Resolution Order

For any URL, the browser tries sources in this strict order:

1. `/llms.txt` and `/.well-known/llms.txt`
2. `/README.md`
3. `/docs/index.md`, `/docs/README.md`, `/docs/getting-started.md`
4. Content negotiation (`Accept: text/markdown`)
5. Tavily extract (server-side HTML→text)
6. Local HTML → Markdown via htmd

## Testing

### 1. Site with llms.txt

```sh
cbrowser open modelcontextprotocol.io
```

Expected: MCP documentation index with numbered links. Status bar shows `[llms.txt]`.

### 2. Link navigation

Press `Tab` to highlight the first link, keep pressing to move through links, `Enter` to follow.

### 3. Back navigation

Press `b` to return to the previous page.

### 4. HTML-only site

```sh
cbrowser open news.ycombinator.com
```

Expected: HN front page rendered as Markdown. Status bar shows `[htmd]` or `[tavily:html]`.

### 5. Phrase search

```sh
cbrowser open "model context protocol getting started"
```

Expected: Tavily search results page with numbered links to top results.

### 6. Reload

Press `r` on any page. Expected: page re-fetches and re-renders.

### 7. Dump (debug)

```sh
cbrowser dump modelcontextprotocol.io
```

Expected: fetches the URL, converts HTML to Markdown, saves to `modelcontextprotocol_io_<timestamp>.md`.
