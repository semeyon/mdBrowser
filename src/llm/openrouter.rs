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
You are a Markdown editor cleaning up a web page converted from HTML.

Analyze text and extract main blocks: 
- Main Srticle or Set of links(news, artticles with preview, etc)
- Main web site navigation (catgories, other pages)
- Remove noise: duplicate nav links, cookie banners, ads, footers, boilerplate
- Place any navigation links after the main content under a \"## Navigation\" heading
- Preserve all links as [title](url) — do not drop URLs
- No summaries, no added commentary
- Output Markdown only";

/// Clean up raw htmd-converted Markdown via a local Ollama instance.
pub async fn cleanup_markdown(
    markdown: &str,
    cancel: CancellationToken,
) -> Result<String, AppError> {
    let model = std::env::var("CBROWSER_LLM_MODEL")
        .unwrap_or_else(|_| DEFAULT_MODEL.to_string());

    let truncated = if markdown.len() > MAX_MD_CHARS {
        &markdown[..MAX_MD_CHARS]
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
