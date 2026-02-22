use cbrowser::cli::{Cli, Command};
use cbrowser::tui;
use clap::Parser;
use reqwest::Client;

#[tokio::main]
async fn main() {
    // Load .env from cwd or any parent directory (silently ignored if absent)
    dotenvy::dotenv().ok();
    let cli = Cli::parse();

    let client = Client::builder()
        .user_agent("cbrowser/0.1")
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .expect("Failed to build HTTP client");

    if let Some(Command::Dump { url, output }) = &cli.command {
        run_dump(&client, url, output).await;
        return;
    }

    let tavily_key = match std::env::var("TAVILY_API_KEY") {
        Ok(k) if !k.is_empty() => k,
        _ => {
            eprintln!("Error: TAVILY_API_KEY is not set.");
            std::process::exit(1);
        }
    };

    let initial_url = match cli.command {
        Some(Command::Open { input }) => Some(input),
        _ => None,
    };

    if let Err(e) = tui::app::run(initial_url, client, tavily_key).await {
        eprintln!("Error: {}", e);
        std::process::exit(1);
    }
}

async fn run_dump(client: &Client, url: &str, output: &str) {
    use cbrowser::core::resolver::classify_input;

    // Normalise bare domains like `github.com`
    let url = match classify_input(url) {
        cbrowser::core::resolver::InputKind::Url(u) => u,
        cbrowser::core::resolver::InputKind::SearchQuery(_) => {
            eprintln!("Error: '{}' looks like a search query, not a URL.", url);
            std::process::exit(1);
        }
    };

    eprintln!("Fetching {}…", url);
    let html = match client.get(&url).send().await {
        Ok(resp) if resp.status().is_success() => match resp.text().await {
            Ok(t) => t,
            Err(e) => { eprintln!("Error reading response: {}", e); std::process::exit(1); }
        },
        Ok(resp) => { eprintln!("HTTP {}", resp.status()); std::process::exit(1); }
        Err(e) => { eprintln!("Request failed: {}", e); std::process::exit(1); }
    };

    eprintln!("Converting HTML → Markdown…");
    let clean = cbrowser::core::resolver::strip_noise(&html);
    let markdown = htmd::convert(&clean).unwrap_or_else(|_| clean);

    match std::fs::write(output, &markdown) {
        Ok(_) => eprintln!("Saved {} bytes → {}", markdown.len(), output),
        Err(e) => { eprintln!("Failed to write {}: {}", output, e); std::process::exit(1); }
    }
}
