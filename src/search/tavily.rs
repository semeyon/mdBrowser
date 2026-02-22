use crate::error::AppError;
use reqwest::Client;
use serde::{Deserialize, Serialize};

const TAVILY_API_URL: &str = "https://api.tavily.com/search";

#[derive(Serialize)]
struct TavilyRequest<'a> {
    query: &'a str,
    max_results: u8,
}

#[derive(Deserialize)]
struct TavilyResponse {
    results: Vec<TavilyResult>,
}

#[derive(Deserialize)]
struct TavilyResult {
    url: String,
    title: String,
    #[serde(default)]
    content: String,
    #[serde(default)]
    score: f32,
    #[serde(default)]
    published_date: Option<String>,
}

pub struct SearchResult {
    pub url: String,
    pub title: String,
    pub snippet: String,
    pub score: f32,
    pub date: Option<String>,
}

/// Search Tavily and return up to `max_results` results with metadata.
pub async fn search(
    client: &Client,
    api_key: &str,
    query: &str,
    max_results: u8,
) -> Result<Vec<SearchResult>, AppError> {
    let body = TavilyRequest { query, max_results };

    let response: TavilyResponse = client
        .post(TAVILY_API_URL)
        .bearer_auth(api_key)
        .json(&body)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    if response.results.is_empty() {
        return Err(AppError::NoSearchResults {
            query: query.to_string(),
        });
    }

    Ok(response
        .results
        .into_iter()
        .map(|r| SearchResult {
            url: r.url,
            title: r.title,
            snippet: r.content,
            score: r.score,
            date: r.published_date,
        })
        .collect())
}
