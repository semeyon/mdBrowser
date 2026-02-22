use crate::error::AppError;
use openrouter_rs::api::chat::ChatCompletionRequest;
use openrouter_rs::{Message, OpenRouterClient};
use openrouter_rs::types::Role;
use tokio_util::sync::CancellationToken;

const DEFAULT_MODEL: &str = "mistralai/mistral-small-3.1-24b-instruct:free";

/// Maximum characters of cleaned HTML sent to the LLM (~15k tokens for most models).
const MAX_HTML_CHARS: usize = 60_000;

const SYSTEM_PROMPT: &str = "\
You are an HTML-to-Markdown converter. Given stripped HTML, output clean Markdown:

Rules:
- Place the MAIN CONTENT first (articles, docs, product info, body text)
- Remove noise: ads, cookie banners, popups, duplicate boilerplate
- If navigation menus exist, include them LAST under a \"## Navigation\" heading
- Preserve all links as [title](url)
- Preserve heading hierarchy (h1→#, h2→##, etc.)
- No summaries, no added commentary
- Output Markdown only";

/// Convert pre-stripped HTML to structured Markdown via OpenRouter.
/// Races the API call against the cancellation token.
pub async fn html_to_markdown(
    api_key: &str,
    html: &str,
    cancel: CancellationToken,
) -> Result<String, AppError> {
    let model = std::env::var("CBROWSER_LLM_MODEL")
        .unwrap_or_else(|_| DEFAULT_MODEL.to_string());

    let truncated = if html.len() > MAX_HTML_CHARS {
        &html[..MAX_HTML_CHARS]
    } else {
        html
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
        .build()
        .map_err(|e| AppError::LlmError(e.to_string()))?;

    let fut = client.send_chat_completion(&request);

    tokio::select! {
        _ = cancel.cancelled() => {
            Err(AppError::LlmError("LLM request cancelled".to_string()))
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
