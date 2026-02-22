use crate::error::AppError;
use ollama_rs::generation::chat::request::ChatMessageRequest;
use ollama_rs::generation::chat::ChatMessage;
use ollama_rs::Ollama;
use tokio::time::Duration;
use tokio_util::sync::CancellationToken;

const DEFAULT_MODEL: &str = "qwen3-coder:30b";
const LLM_TIMEOUT_SECS: u64 = 40;

/// Maximum characters of Markdown sent to the LLM (~6k tokens).
const MAX_MD_CHARS: usize = 24_0000;

const SYSTEM_PROMPT: &str = "\
You are a precision extractor for raw markdown/text of a news homepage (example: https://ria.ru/).
Your job: extract ONLY 4 blocks: HERO, TOP NEWS, TOPIC OF THE DAY / THEMATIC FEED, and BOTTOM NAVIGATION.
Return Markdown. Be strict about link correctness. Do NOT invent anything.

CRITICAL LINK RULES (MUST FOLLOW)
1) Output ONLY URLs you can see in the raw text. Never guess a URL.
2) Prefer canonical article URLs that look like:
   - https://ria.ru/YYYYMMDD/some-slug-##########.html
   - or a close equivalent on the same domain.
3) If a candidate title has multiple nearby URLs, pick the one that:
   - is on ria.ru, AND
   - contains /YYYYMMDD/, AND
   - ends with .html (or clearly looks like an article page),
   - and is closest to the title in the raw text.
4) If you cannot confidently match a title to a correct article URL, DO NOT output that item. (Better missing than wrong.)
5) Convert relative URLs (starting with “/”) into absolute using base:
   EXAMPLE_BASE_URL = https://ria.ru
   Example: /politics/ -> https://ria.ru/politics/

TIME RULES
- Time must be exactly HH:MM if present near the item; otherwise omit time.
- Do not infer dates/times.

IMAGE RULES (HERO / TOPIC LEAD ONLY)
- Use image URL only if it’s explicitly present and looks like an image file URL (jpg/png/webp).
- If multiple images are near, pick the closest one to the hero/lead title.

WHAT TO EXTRACT

A) HERO / lead story (exactly ONE)
Selection rules (in order):
1) Find the first prominent story card after the top category menu area.
2) HERO must have:
   - a title, AND
   - a valid article URL (per Critical Link Rules).
3) Prefer a hero candidate that also has an image URL nearby.
Output fields:
- Title
- Time (if present)
- Link (must be valid article URL)
- Image (optional)
- Alt/caption (optional, only if explicitly present)

B) TOP NEWS (the “Главное” block)
1) Locate the section explicitly labeled “Главное”.
2) Extract items that belong to this section only, stopping at the next clear section boundary
   (e.g., “Популярное”, “Рекомендуемое”, category headers, “Сейчас читают”, footer).
3) Each item must have:
   - a title, AND
   - a valid article URL (per Critical Link Rules).
4) For each item, also capture time if present.
5) Exclude any item that fails URL matching.

C) TOPIC OF THE DAY / THEMATIC FEED (exactly ONE topic block)
1) Find a thematic block with a clear theme header (e.g., “Специальная военная операция…”, “СВО”, or another theme title)
   followed by multiple related article links.
2) Output:
   - Topic name (theme title)
   - Lead item (if present): title + valid article URL + time (optional) + image (optional)
   - Stories list: each story needs title + valid article URL + time (optional)
3) Do not confuse with:
   - “Recommended”, “Now reading / Сейчас читают”, generic category menus, ads/widgets.
4) If multiple candidates exist, pick the one with the highest number of valid article links.

D) BOTTOM NAVIGATION (core categories only)
1) Near the end, extract the core category links (8–15 items typical).
2) Include only category-type URLs (often section roots like /politics/, /society/, /economy/, /world/, etc.).
3) Exclude anything that is:
   - social links, apps, RSS, archive, advertising, privacy/terms/rules, contacts, press center, feedback forms.
4) Deduplicate by title (case-insensitive).

NOISE TO IGNORE (DO NOT EXTRACT)
- login/registration/recovery forms, modals, “loader”, empty images, comment bans, feedback forms, legal blocks (except nav),
  social networks, app store links, RSS, archive links, contacts.

OUTPUT (Markdown) — use EXACTLY this structure:

## HERO
- Title: ...
- Time: ...            (omit if missing)
- Link: ...
- Image: ...           (omit if missing)
- Alt/caption: ...     (omit if missing)

## TOP NEWS
1. [Title](URL) — HH:MM (omit time if missing)
2. ...

## TOPIC OF THE DAY / THEMATIC FEED
- Topic: ...
- Lead item: [Title](URL) — HH:MM   (omit if no valid lead item)
- Stories:
  - [Title](URL) — HH:MM
  - ...

## BOTTOM NAVIGATION
- [Category](URL)
- [Category](URL)

FINAL VALIDATION BEFORE YOU ANSWER
- Every HERO/TOP NEWS/TOPIC story link must satisfy the Critical Link Rules.
- If a link looks like a category page, social page, or service page, do not use it for stories.
- If you’re unsure about a mapping, drop the item.";

/// Clean up raw htmd-converted Markdown via a local Ollama instance.
pub async fn cleanup_markdown(
    markdown: &str,
    cancel: CancellationToken,
) -> Result<String, AppError> {
    let model = std::env::var("CBROWSER_LLM_MODEL")
        .unwrap_or_else(|_| DEFAULT_MODEL.to_string());

    let truncated = if markdown.len() > MAX_MD_CHARS {
        let mut end = MAX_MD_CHARS;
        while !markdown.is_char_boundary(end) {
            end -= 1;
        }
        &markdown[..end]
    } else {
        markdown
    };

    let host = std::env::var("OLLAMA_HOST").unwrap_or_else(|_| "http://localhost".to_string());
    let port = std::env::var("OLLAMA_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(11434u16);

    let ollama = Ollama::new(host, port);

    let request = ChatMessageRequest::new(
        model,
        vec![
            ChatMessage::system(SYSTEM_PROMPT.to_string()),
            ChatMessage::user(truncated.to_string()),
        ],
    );

    let fut = ollama.send_chat_messages(request);

    tokio::select! {
        _ = cancel.cancelled() => {
            Err(AppError::LlmError("LLM request cancelled".to_string()))
        }
        _ = tokio::time::sleep(Duration::from_secs(LLM_TIMEOUT_SECS)) => {
            Err(AppError::LlmError(format!("LLM timed out after {}s", LLM_TIMEOUT_SECS)))
        }
        result = fut => {
            result
                .map(|r| r.message.content)
                .map_err(|e| AppError::LlmError(e.to_string()))
        }
    }
}
