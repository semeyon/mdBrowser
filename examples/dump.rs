use cbrowser::core::resolver::{resolve, classify_input, InputKind};
use reqwest::Client;
use tokio_util::sync::CancellationToken;

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    let input = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    let input = if input.is_empty() { "github.com".to_string() } else { input };
    let or_key = std::env::var("OPENROUTER_API_KEY").unwrap();
    let client = Client::builder().user_agent("cbrowser/0.1")
        .timeout(std::time::Duration::from_secs(60)).build().unwrap();
    let url = match classify_input(&input) {
        InputKind::Url(u) => u,
        InputKind::SearchQuery(_) => { eprintln!("pass a URL"); return; }
    };
    let result = resolve(&url, &client, &or_key, CancellationToken::new()).await.unwrap();
    eprintln!("=== source: {} ===", result.source.label());
    println!("{}", &result.markdown[..result.markdown.len().min(3000)]);
}
