use crate::core::navigation::IndexedLink;
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use regex_lite::Regex;
use std::sync::OnceLock;

/// Remove MDX/JSX components from a Markdown string before rendering.
fn strip_mdx(input: &str) -> String {
    static RE_IMG: OnceLock<Regex> = OnceLock::new();
    static RE_JSX_LINE: OnceLock<Regex> = OnceLock::new();

    let re_img = RE_IMG.get_or_init(|| Regex::new(r"(?s)<img\b[^>]*?/?>").unwrap());
    let re_jsx = RE_JSX_LINE.get_or_init(|| {
        Regex::new(r"^\s*</?[A-Z][A-Za-z0-9]*(\s[^>]*)?\s*/?>\s*$").unwrap()
    });

    let s = re_img.replace_all(input, "");

    let mut out = String::new();
    let mut prev_blank = false;
    for line in s.lines() {
        if re_jsx.is_match(line) {
            continue;
        }
        let is_blank = line.trim().is_empty();
        if is_blank && prev_blank {
            continue;
        }
        out.push_str(line);
        out.push('\n');
        prev_blank = is_blank;
    }
    out
}

/// Extract links and rewrite markdown for display.
/// Returns (indexed_links, rewritten_markdown).
pub fn extract_and_rewrite(markdown: &str) -> (Vec<IndexedLink>, String) {
    let markdown = strip_mdx(markdown);
    let markdown = markdown.as_str();

    // Pass 1: collect (title, url) pairs using pulldown-cmark
    let mut raw_links: Vec<(String, String)> = Vec::new();
    let parser = Parser::new(markdown);

    let mut in_link = false;
    let mut current_url = String::new();
    let mut current_title = String::new();

    for event in parser {
        match event {
            Event::Start(Tag::Link { dest_url, .. }) => {
                in_link = true;
                current_url = dest_url.to_string();
                current_title.clear();
            }
            Event::Text(text) if in_link => {
                current_title.push_str(&text);
            }
            Event::End(TagEnd::Link) => {
                if !current_url.is_empty() {
                    raw_links.push((current_title.clone(), current_url.clone()));
                }
                in_link = false;
                current_url.clear();
                current_title.clear();
            }
            _ => {}
        }
    }

    // Deduplicate by URL while preserving first-occurrence order
    let mut seen_urls = std::collections::HashSet::new();
    let mut indexed: Vec<IndexedLink> = Vec::new();
    let mut index = 1usize;

    for (title, url) in &raw_links {
        if seen_urls.insert(url.clone()) {
            indexed.push(IndexedLink {
                index,
                title: title.clone(),
                url: url.clone(),
            });
            index += 1;
        }
    }

    // Pass 2: rewrite [title](url) → [N] title in the cleaned markdown string
    let mut rewritten = markdown.to_string();
    for link in &indexed {
        let pattern = format!("[{}]({})", link.title, link.url);
        let replacement = format!("[{}] {}", link.index, link.title);
        rewritten = rewritten.replace(&pattern, &replacement);
    }

    (indexed, rewritten)
}

/// Extract links without rendering — used when redisplaying cached history entries.
pub fn extract_links_only(markdown: &str) -> Vec<IndexedLink> {
    extract_and_rewrite(markdown).0
}
