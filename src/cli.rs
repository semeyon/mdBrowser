use clap::{Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(name = "cbrowser", about = "Console-first, keyboard-driven terminal browser")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Open a URL or search phrase
    Open {
        /// URL or search phrase to open
        input: String,
    },
    /// Go back to the previous page
    Back,
    /// Reload the current page
    Reload,
    /// Fetch a URL, convert HTML → Markdown, and save to a file for debugging
    Dump {
        /// URL to fetch
        url: String,
        /// Output file (default: dump.md)
        #[arg(short, long, default_value = "dump.md")]
        output: String,
    },
}
