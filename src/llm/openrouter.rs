use crate::error::AppError;
use ollama_rs::generation::chat::request::ChatMessageRequest;
use ollama_rs::generation::chat::ChatMessage;
use ollama_rs::Ollama;
use tokio::time::Duration;
use tokio_util::sync::CancellationToken;

const DEFAULT_MODEL: &str = "gemma3:latest";
const LLM_TIMEOUT_SECS: u64 = 40;

/// Maximum characters of Markdown sent to the LLM (~6k tokens).
const MAX_MD_CHARS: usize = 24_000;

const SYSTEM_PROMPT: &str = "\
You are a careful content extractor working with raw markdown/text from the homepage of a news website (example: ria.ru).
Your goal: extract ONLY 4 blocks: HERO, \"TOP NEWS\", \"TOPIC OF THE DAY / THEMATIC FEED\", and \"BOTTOM NAVIGATION\".
Return the result in Markdown. Be flexible: if a field (time/image) is missing, just omit it. Do not invent anything.

WHAT TO EXTRACT:

1) HERO / lead story
- Usually the most prominent card right after the top categories menu.
- Signals: large image + main headline + link to an article + often a time.
- Output: title, time (if present), link, image URL (if present), image alt/caption (if present).

2) \"TOP NEWS\" (the main headlines of the day)
- Find the section explicitly labeled \"Главное\" (or the equivalent \"Top/Latest/Headlines\" depending on the site).
- Extract the list of stories inside it: title + time (if present) + link.
- Stop when the next major section starts (e.g., \"Popular\", \"Recommended\", category blocks like \"Culture\", \"Now reading\", footer, etc.).

3) Topic of the day / thematic feed
- Find a block that has a clear topic name (e.g., \"Special military operation\", \"SVO\", or any other thematic header) plus several related links.
- Output: topic name; then (if present) the topic lead item; then the list of related stories (title + time + link).
- Do not confuse this with \"Now reading\" or \"Recommended\".

4) Basic bottom navigation
- Near the end of the text, find a set of category/navigation links (often a repeat of the main site sections).
- Output ONLY core categories (e.g., Politics, Society, Economy, World, Incidents, Sport, Science, Culture, Realty, Religion, Tourism...).
- Ignore: social links, apps, RSS, archive, advertising, privacy/terms/rules, contacts, press center.

GENERAL RULES:
- Do not make up data. If it's not in the text, don't add it.
- Convert relative links to absolute: if a link starts with \"/\", prepend the site's base URL (e.g., \"https://ria.ru\").
- Remove noise (loader, empty images, login/registration forms, feedback forms, comments/ban messages, etc.).
- If a block can't be found, still print the block header and write \"Not found in text\".

OUTPUT FORMAT (Markdown):

## HERO
- Title: ...
- Time: ...
- Link: ...
- Image: ...
- Alt/caption: ...

## TOP NEWS
1. [Title](URL) — HH:MM
2. ...

## TOPIC OF THE DAY / THEMATIC FEED
- Topic: ...
- Lead item (if any): [Title](URL) — HH:MM
- Stories:
  - [Title](URL) — HH:MM
  - ...

## BOTTOM NAVIGATION
- [Category](URL)
- [Category](URL)";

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
