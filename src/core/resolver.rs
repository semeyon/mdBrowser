use crate::error::AppError;
use regex_lite::Regex;
use reqwest::Client;
use std::sync::OnceLock;
use tokio::sync::mpsc::UnboundedSender;
use url::Url;

pub type StatusTx = UnboundedSender<String>;

#[derive(Debug, Clone)]
pub enum ContentSource {
    LlmsTxt,
    DirectMd,
    Readme,
    DocsMd,
    TavilyExtract,
    HtmlViaHtmd,
    Search,
}

impl ContentSource {
    pub fn label(&self) -> &'static str {
        match self {
            ContentSource::LlmsTxt => "llms.txt",
            ContentSource::DirectMd => ".md",
            ContentSource::Readme => "README.md",
            ContentSource::DocsMd => "docs/*.md",
            ContentSource::TavilyExtract => "tavily:html",
            ContentSource::HtmlViaHtmd => "htmd",
            ContentSource::Search => "tavily",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedContent {
    pub url: String,
    pub markdown: String,
    pub source: ContentSource,
}

static BARE_DOMAIN_RE: OnceLock<Regex> = OnceLock::new();

fn bare_domain_re() -> &'static Regex {
    BARE_DOMAIN_RE.get_or_init(|| {
        Regex::new(r"(?i)^[a-z0-9][a-z0-9\-]*(\.[a-z0-9\-]+)+(:[0-9]+)?(/.*)?$").unwrap()
    })
}

/// Classify raw user input into either a URL string or a search query string.
pub enum InputKind {
    Url(String),
    SearchQuery(String),
}

pub fn classify_input(input: &str) -> InputKind {
    let trimmed = input.trim();

    // Whitespace → search query
    if trimmed.contains(' ') {
        return InputKind::SearchQuery(trimmed.to_string());
    }

    // Valid URL as-is
    if Url::parse(trimmed).is_ok() {
        return InputKind::Url(trimmed.to_string());
    }

    // Bare domain like `example.com` or `modelcontextprotocol.io`
    if bare_domain_re().is_match(trimmed) {
        return InputKind::Url(format!("https://{}", trimmed));
    }

    InputKind::SearchQuery(trimmed.to_string())
}

/// Normalized host key for session cache: scheme + host + port (if non-default).
/// Returns None for non-http(s) or parse failure.
pub fn host_key(url_str: &str) -> Option<String> {
    let u = Url::parse(url_str).ok()?;
    let scheme = u.scheme();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = u.host_str()?;
    let default_port = if scheme == "https" { 443 } else { 80 };
    let port = u.port().unwrap_or(default_port);
    if port == default_port {
        Some(format!("{}://{}", scheme, host))
    } else {
        Some(format!("{}://{}:{}", scheme, host, port))
    }
}

/// Attempt to GET a text resource at `base_url + path`.
/// Returns `None` if the response is not 200-OK or has an HTML content-type.
async fn try_fetch_text(client: &Client, base: &Url, path: &str) -> Option<String> {
    let target = base.join(path).ok()?;
    let resp = client.get(target.as_str()).send().await.ok()?;

    if !resp.status().is_success() {
        return None;
    }

    // Reject HTML responses (we want plain text / markdown)
    if let Some(ct) = resp.headers().get("content-type") {
        let ct_str = ct.to_str().unwrap_or("");
        if ct_str.contains("text/html") {
            return None;
        }
    }

    let text = resp.text().await.ok()?;
    if text.trim().is_empty() {
        return None;
    }
    Some(text)
}

macro_rules! status {
    ($tx:expr, $($arg:tt)*) => {
        let _ = $tx.send(format!($($arg)*));
    };
}

/// Try only the given source (for same-host navigation using session cache).
/// Returns Ok(Some(content)) on success, Ok(None) when this source doesn't apply or fails.
async fn try_single_source(
    url_str: &str,
    client: &Client,
    base: &Url,
    stx: &StatusTx,
    tavily_key: &str,
    source: ContentSource,
) -> Result<Option<ResolvedContent>, AppError> {
    let out = match source {
        ContentSource::DirectMd => {
            if base.path().ends_with(".md") {
                status!(stx, "Fetching {} (cached: .md)…", url_str);
                try_fetch_text(client, base, base.path()).await.map(|md| ResolvedContent {
                    url: url_str.to_string(),
                    markdown: md,
                    source: ContentSource::DirectMd,
                })
            } else {
                status!(stx, "Requesting text/markdown (cached)…");
                try_fetch_markdown(client, url_str).await.map(|md| ResolvedContent {
                    url: url_str.to_string(),
                    markdown: md,
                    source: ContentSource::DirectMd,
                })
            }
        }
        ContentSource::LlmsTxt => {
            status!(stx, "Checking /llms.txt (cached)…");
            if let Some(md) = try_fetch_text(client, base, "/llms.txt").await {
                Some(ResolvedContent {
                    url: url_str.to_string(),
                    markdown: md,
                    source: ContentSource::LlmsTxt,
                })
            } else {
                status!(stx, "Checking /.well-known/llms.txt (cached)…");
                try_fetch_text(client, base, "/.well-known/llms.txt").await.map(|md| ResolvedContent {
                    url: url_str.to_string(),
                    markdown: md,
                    source: ContentSource::LlmsTxt,
                })
            }
        }
        ContentSource::Readme => {
            status!(stx, "Checking /README.md (cached)…");
            try_fetch_text(client, base, "/README.md").await.map(|md| ResolvedContent {
                url: url_str.to_string(),
                markdown: md,
                source: ContentSource::Readme,
            })
        }
        ContentSource::DocsMd => {
            let doc_paths = ["/docs/index.md", "/docs/README.md", "/docs/getting-started.md"];
            for path in &doc_paths {
                status!(stx, "Checking {} (cached)…", path);
                if let Some(md) = try_fetch_text(client, base, path).await {
                    return Ok(Some(ResolvedContent {
                        url: url_str.to_string(),
                        markdown: md,
                        source: ContentSource::DocsMd,
                    }));
                }
            }
            None
        }
        ContentSource::TavilyExtract => {
            status!(stx, "Extracting via Tavily (cached)…");
            match crate::search::tavily::extract(client, tavily_key, url_str).await {
                Ok(Some(page)) => {
                    let markdown = if page.title.is_empty() {
                        page.raw_content
                    } else {
                        format!("# {}\n\n{}", page.title, page.raw_content)
                    };
                    Some(ResolvedContent {
                        url: url_str.to_string(),
                        markdown,
                        source: ContentSource::TavilyExtract,
                    })
                }
                _ => None,
            }
        }
        ContentSource::HtmlViaHtmd => {
            status!(stx, "Fetching HTML (cached: htmd)…");
            let html = fetch_html(client, url_str).await?;
            let (title, description) = extract_meta(&html);
            let header = meta_header(title.as_deref(), description.as_deref());
            status!(stx, "Converting HTML → Markdown…");
            let clean_html = strip_noise(&html);
            let raw_md = format!(
                "{}{}",
                header,
                htmd::convert(&clean_html).unwrap_or_else(|_| clean_html)
            );
            Some(ResolvedContent {
                url: url_str.to_string(),
                markdown: raw_md,
                source: ContentSource::HtmlViaHtmd,
            })
        }
        ContentSource::Search => return Ok(None),
    };

    Ok(out)
}

/// Full resolution pipeline. Steps are tried strictly in order.
/// When host_hint is Some(source), try that source first (for same-host navigation);
/// if it fails or returns None, fall back to the full pipeline.
pub async fn resolve(
    url_str: &str,
    client: &Client,
    stx: &StatusTx,
    tavily_key: &str,
    host_hint: Option<ContentSource>,
) -> Result<ResolvedContent, AppError> {
    let base = Url::parse(url_str).map_err(|_| AppError::InvalidInput(url_str.to_string()))?;

    // Same-host: try only the method that worked for this host first.
    if let Some(source) = host_hint {
        if let Ok(Some(content)) =
            try_single_source(url_str, client, &base, stx, tavily_key, source).await
        {
            return Ok(content);
        }
        // Hint failed (e.g. different path); fall through to full pipeline.
    }

    // Step 0: direct .md URL
    if base.path().ends_with(".md") {
        status!(stx, "Fetching {}…", url_str);
        if let Some(md) = try_fetch_text(client, &base, base.path()).await {
            return Ok(ResolvedContent { url: url_str.to_string(), markdown: md, source: ContentSource::DirectMd });
        }
    }

    // Step 1: /llms.txt
    status!(stx, "Checking /llms.txt…");
    if let Some(md) = try_fetch_text(client, &base, "/llms.txt").await {
        return Ok(ResolvedContent { url: url_str.to_string(), markdown: md, source: ContentSource::LlmsTxt });
    }

    // Step 1b: /.well-known/llms.txt
    status!(stx, "Checking /.well-known/llms.txt…");
    if let Some(md) = try_fetch_text(client, &base, "/.well-known/llms.txt").await {
        return Ok(ResolvedContent { url: url_str.to_string(), markdown: md, source: ContentSource::LlmsTxt });
    }

    // Step 2: /README.md
    status!(stx, "Checking /README.md…");
    if let Some(md) = try_fetch_text(client, &base, "/README.md").await {
        return Ok(ResolvedContent { url: url_str.to_string(), markdown: md, source: ContentSource::Readme });
    }

    // Step 3: docs/*.md heuristics
    let doc_paths = ["/docs/index.md", "/docs/README.md", "/docs/getting-started.md"];
    for path in &doc_paths {
        status!(stx, "Checking {}…", path);
        if let Some(md) = try_fetch_text(client, &base, path).await {
            return Ok(ResolvedContent { url: url_str.to_string(), markdown: md, source: ContentSource::DocsMd });
        }
    }

    // Step 3.5: content negotiation — ask for text/markdown directly
    status!(stx, "Requesting text/markdown from server…");
    if let Some(md) = try_fetch_markdown(client, url_str).await {
        return Ok(ResolvedContent { url: url_str.to_string(), markdown: md, source: ContentSource::DirectMd });
    }

    // Step 4: Tavily extract — server-side HTML→text conversion
    status!(stx, "Extracting via Tavily…");
    match crate::search::tavily::extract(client, tavily_key, url_str).await {
        Ok(Some(page)) => {
            let markdown = if page.title.is_empty() {
                page.raw_content
            } else {
                format!("# {}\n\n{}", page.title, page.raw_content)
            };
            return Ok(ResolvedContent {
                url: url_str.to_string(),
                markdown,
                source: ContentSource::TavilyExtract,
            });
        }
        Ok(None) => {
            status!(stx, "Tavily returned no content, falling back to htmd…");
        }
        Err(e) => {
            status!(stx, "Tavily extract failed ({}), falling back to htmd…", e);
        }
    }

    // Step 5: HTML → htmd fallback
    status!(stx, "Fetching HTML…");
    let html = fetch_html(client, url_str).await?;

    let (title, description) = extract_meta(&html);
    let header = meta_header(title.as_deref(), description.as_deref());

    status!(stx, "Converting HTML → Markdown…");
    let clean_html = strip_noise(&html);
    let raw_md = format!("{}{}", header, htmd::convert(&clean_html).unwrap_or_else(|_| clean_html));

    Ok(ResolvedContent { url: url_str.to_string(), markdown: raw_md, source: ContentSource::HtmlViaHtmd })
}

/// Remove script/style/noscript/svg blocks from HTML before passing to htmd.
pub fn strip_noise(html: &str) -> String {
    // regex_lite has no backreferences — use one pattern per tag.
    static SCRIPT: OnceLock<regex_lite::Regex> = OnceLock::new();
    static STYLE: OnceLock<regex_lite::Regex> = OnceLock::new();
    static NOSCRIPT: OnceLock<regex_lite::Regex> = OnceLock::new();
    static SVG: OnceLock<regex_lite::Regex> = OnceLock::new();

    let s = SCRIPT
        .get_or_init(|| regex_lite::Regex::new(r"(?i)<script(\s[^>]*)?>[\s\S]*?</script>").unwrap())
        .replace_all(html, "");
    let s = STYLE
        .get_or_init(|| regex_lite::Regex::new(r"(?i)<style(\s[^>]*)?>[\s\S]*?</style>").unwrap())
        .replace_all(&s, "");
    let s = NOSCRIPT
        .get_or_init(|| regex_lite::Regex::new(r"(?i)<noscript(\s[^>]*)?>[\s\S]*?</noscript>").unwrap())
        .replace_all(&s, "");
    SVG
        .get_or_init(|| regex_lite::Regex::new(r"(?i)<svg(\s[^>]*)?>[\s\S]*?</svg>").unwrap())
        .replace_all(&s, "")
        .into_owned()
}

/// Extract `<title>` and `<meta name="description">` from raw HTML.
/// Returns (title, description), either may be None if not found.
pub fn extract_meta(html: &str) -> (Option<String>, Option<String>) {
    static TITLE: OnceLock<Regex> = OnceLock::new();
    static DESC1: OnceLock<Regex> = OnceLock::new(); // name then content
    static DESC2: OnceLock<Regex> = OnceLock::new(); // content then name

    let title = TITLE
        .get_or_init(|| Regex::new(r"(?i)<title[^>]*>([^<]+)</title>").unwrap())
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
        .filter(|s| !s.is_empty());

    let description = DESC1
        .get_or_init(|| {
            Regex::new(r#"(?i)<meta[^>]+name\s*=\s*"description"[^>]+content\s*=\s*"([^"]+)""#)
                .unwrap()
        })
        .captures(html)
        .or_else(|| {
            DESC2
                .get_or_init(|| {
                    Regex::new(
                        r#"(?i)<meta[^>]+content\s*=\s*"([^"]+)"[^>]+name\s*=\s*"description""#,
                    )
                    .unwrap()
                })
                .captures(html)
        })
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
        .filter(|s| !s.is_empty());

    (title, description)
}

/// Build a metadata header string from title and description.
pub fn meta_header(title: Option<&str>, description: Option<&str>) -> String {
    let mut header = String::new();
    if let Some(t) = title {
        header.push_str(&format!("title: {}\n", t));
    }
    if let Some(d) = description {
        header.push_str(&format!("description: {}\n", d));
    }
    if !header.is_empty() {
        header.push('\n');
    }
    header
}

/// Request the URL with Accept: text/markdown, text/plain.
/// Returns Some only if the server responds with a non-HTML text body.
async fn try_fetch_markdown(client: &Client, url: &str) -> Option<String> {
    let resp = client
        .get(url)
        .header("Accept", "text/markdown, text/plain;q=0.9, */*;q=0.1")
        .send()
        .await
        .ok()?;

    if !resp.status().is_success() {
        return None;
    }

    let ct = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    // Accept only if server actually served non-HTML text
    if ct.contains("text/html") || ct.contains("application/") {
        return None;
    }

    let text = resp.text().await.ok()?;
    if text.trim().is_empty() {
        return None;
    }
    Some(text)
}

async fn fetch_html(client: &Client, url: &str) -> Result<String, AppError> {
    let resp = client.get(url).send().await?;
    if !resp.status().is_success() {
        return Err(AppError::ResolutionFailed {
            url: url.to_string(),
        });
    }
    Ok(resp.text().await?)
}

/// Resolve a link (possibly relative) against a base URL string.
pub fn resolve_link(base_url: &str, link: &str) -> Option<String> {
    Url::parse(base_url)
        .ok()
        .and_then(|b| b.join(link).ok())
        .map(|u| u.to_string())
}
