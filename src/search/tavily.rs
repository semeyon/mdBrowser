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
    #[allow(dead_code)]
    title: String,
}

/// Search Tavily and return the URL of the top result.
pub async fn search_top_url(
    client: &Client,
    api_key: &str,
    query: &str,
) -> Result<String, AppError> {
    let body = TavilyRequest {
        query,
        max_results: 3,
    };

    let response: TavilyResponse = client
        .post(TAVILY_API_URL)
        .bearer_auth(api_key)
        .json(&body)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    response
        .results
        .into_iter()
        .next()
        .map(|r| r.url)
        .ok_or_else(|| AppError::NoSearchResults {
            query: query.to_string(),
        })
}
