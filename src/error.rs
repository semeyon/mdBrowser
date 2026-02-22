use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("Could not resolve content for URL: {url}")]
    ResolutionFailed { url: String },

    #[error("No search results for query: {query}")]
    NoSearchResults { query: String },

    #[error("LLM error: {0}")]
    LlmError(String),

    #[error("Invalid input: {0}")]
    InvalidInput(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}
