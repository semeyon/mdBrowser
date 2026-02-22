use cbrowser::cli::{Cli, Command};
use cbrowser::tui;
use clap::Parser;
use reqwest::Client;

#[tokio::main]
async fn main() {
    // Load .env from cwd or any parent directory (silently ignored if absent)
    dotenvy::dotenv().ok();
    let cli = Cli::parse();

    let openrouter_key = match std::env::var("OPENROUTER_API_KEY") {
        Ok(k) if !k.is_empty() => k,
        _ => {
            eprintln!("Error: OPENROUTER_API_KEY is not set.");
            std::process::exit(1);
        }
    };
    let tavily_key = match std::env::var("TAVILY_API_KEY") {
        Ok(k) if !k.is_empty() => k,
        _ => {
            eprintln!("Error: TAVILY_API_KEY is not set.");
            std::process::exit(1);
        }
    };

    let client = Client::builder()
        .user_agent("cbrowser/0.1")
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .expect("Failed to build HTTP client");

    let initial_url = match cli.command {
        Some(Command::Open { input }) => Some(input),
        _ => None,
    };

    if let Err(e) = tui::app::run(initial_url, client, openrouter_key, tavily_key).await {
        eprintln!("Error: {}", e);
        std::process::exit(1);
    }
}
