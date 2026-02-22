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
}
