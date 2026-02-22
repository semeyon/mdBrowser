# cbrowser

Console-first, keyboard-driven terminal browser. Renders Markdown natively; converts HTML-only sites via LLM.

## Requirements

- Rust 1.75+ (`rustup` recommended)
- `OPENROUTER_API_KEY` — for HTML→Markdown conversion ([openrouter.ai](https://openrouter.ai))
- `TAVILY_API_KEY` — for phrase search ([tavily.com](https://tavily.com))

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
export OPENROUTER_API_KEY=sk-or-...   # required for HTML-only sites
export TAVILY_API_KEY=tvly-...        # required for phrase search
export CBROWSER_LLM_MODEL=google/gemini-flash-1.5  # optional, this is the default
```

## Usage

```sh
# Open a URL (bare domain, or full URL)
cbrowser open modelcontextprotocol.io
cbrowser open https://github.com/tokio-rs/tokio

# Search by phrase (requires TAVILY_API_KEY)
cbrowser open "rust async runtime comparison"
```

Once a page loads you enter an interactive REPL:

| Input | Action |
|---|---|
| `1`–`N` | Follow indexed link |
| `back` or `b` | Go back one page |
| `reload` or `r` | Reload current page |
| any URL or phrase | Navigate to URL or search |
| `quit`, `q`, `exit` | Exit |

## Test

### 1. Site with llms.txt (no API keys needed)

```sh
cbrowser open modelcontextprotocol.io
```

Expected: renders the MCP documentation index with 89 numbered links. Header shows `(llms.txt)`.

### 2. Link navigation

After step 1, at the `>` prompt:

```
> 40
```

Expected: navigates to `docs/getting-started/intro.md`, header shows `(.md)`, MCP intro page renders without JSX components.

### 3. Back navigation

```
> back
```

Expected: returns to the MCP index page.

### 4. HTML-only site (requires OPENROUTER_API_KEY)

```sh
cbrowser open news.ycombinator.com
```

Expected: HN front page rendered as Markdown. Header shows `(HTML→LLM)`.

### 5. Phrase search (requires TAVILY_API_KEY)

```sh
cbrowser open "model context protocol getting started"
```

Expected: Tavily selects the top result, resolves it, renders the page.

### 6. Reload

At any page, type `reload` or `r`. Expected: page re-fetches and re-renders.
