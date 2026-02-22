use crate::error::AppError;
use openrouter_rs::api::chat::ChatCompletionRequest;
use openrouter_rs::types::Role;
use openrouter_rs::{Message, OpenRouterClient};
use tokio::time::Duration;
use tokio_util::sync::CancellationToken;

const LLM_TIMEOUT_SECS: u64 = 40;

const MODEL: &str = "arcee-ai/trinity-large-preview:free";

/// Maximum characters of Markdown sent to the LLM (~6k tokens).
const MAX_MD_CHARS: usize = 24_000;
/// Cap LLM output to avoid runaway generation.
const MAX_OUTPUT_TOKENS: u32 = 2048;

const SYSTEM_PROMPT: &str = "\
You are a Markdown editor cleaning up a web page converted from HTML.

Rules:
- Keep ONLY the main article content or list of articles/posts
- Remove noise: duplicate nav links, cookie banners, ads, footers, boilerplate
- Place any navigation links after the main content under a \"## Navigation\" heading
- Preserve all links as [title](url) — do not drop URLs
- Preserve heading hierarchy
- No summaries, no added commentary
- Output Markdown only";

/// Clean up raw htmd-converted Markdown via OpenRouter.
/// Sends Markdown (not HTML) — smaller payload, better LLM results.
pub async fn cleanup_markdown(
    api_key: &str,
    markdown: &str,
    cancel: CancellationToken,
) -> Result<String, AppError> {
    let model = std::env::var("CBROWSER_LLM_MODEL").unwrap_or_else(|_| MODEL.to_string());

    let truncated = if markdown.len() > MAX_MD_CHARS {
        &markdown[..MAX_MD_CHARS]
    } else {
        markdown
    };

    let client = OpenRouterClient::builder()
        .api_key(api_key)
        .http_referer("https://github.com/cbrowser")
        .x_title("cbrowser")
        .build()
        .map_err(|e| AppError::LlmError(e.to_string()))?;

    let request = ChatCompletionRequest::builder()
        .model(model)
        .messages(vec![
            Message::new(Role::System, SYSTEM_PROMPT),
            Message::new(Role::User, truncated),
        ])
        .temperature(0.0)
        .max_tokens(MAX_OUTPUT_TOKENS)
        .build()
        .map_err(|e| AppError::LlmError(e.to_string()))?;

    let fut = client.send_chat_completion(&request);

    tokio::select! {
        _ = cancel.cancelled() => {
            Err(AppError::LlmError("LLM request cancelled".to_string()))
        }
        _ = tokio::time::sleep(Duration::from_secs(LLM_TIMEOUT_SECS)) => {
            Err(AppError::LlmError(format!("LLM timed out after {}s", LLM_TIMEOUT_SECS)))
        }
        result = fut => {
            let response = result.map_err(|e| AppError::LlmError(e.to_string()))?;
            response
                .choices
                .first()
                .and_then(|c| c.content())
                .map(|s| s.to_string())
                .ok_or_else(|| AppError::LlmError("Empty response from LLM".to_string()))
        }
    }
}
