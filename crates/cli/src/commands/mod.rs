//! Subcommands of the `grat` CLI.

pub mod auth;
pub mod clean;
pub mod completions;
pub mod db;
pub mod diagnostic;
pub mod history;
pub mod search_error;
pub mod serve;

use clap::{Parser, Subcommand};

/// Soroban transaction debugger.
#[derive(Parser, Debug)]
#[command(
    name = "grat",
    version = grat_core::VERSION,
    about = "Soroban transaction debugger - from cryptic error to root cause in one command"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Start the local trace-streaming server (HTTP + WebSocket)
    Serve(serve::ServeArgs),
    /// Search the error taxonomy by code, name or keyword
    SearchError(search_error::SearchErrorArgs),
    /// Manage the local error-taxonomy database
    Db(db::DbArgs),
    /// Manage authentication and stored credentials
    Auth(auth::AuthArgs),
    /// Run environment and RPC connectivity self-checks
    Diagnostic(diagnostic::DiagnosticArgs),
    /// Show locally cached (decoded) transaction artifacts
    History(history::HistoryArgs),
    /// Prune local caches
    Clean(clean::CleanArgs),
    /// Generate shell completion scripts
    Completions(completions::CompletionsArgs),
}

/// Dispatch a parsed command line.
///
/// `completions` is handled before anything that touches configuration or the
/// network so it works offline and in a broken environment.
pub async fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.command {
        Commands::Serve(args) => serve::run(args).await,
        Commands::SearchError(args) => search_error::run(&args),
        Commands::Db(args) => db::run(&args).await,
        Commands::Auth(args) => auth::run(&args),
        Commands::Diagnostic(args) => diagnostic::run(&args).await,
        Commands::History(args) => history::run(&args),
        Commands::Clean(args) => clean::run(&args),
        Commands::Completions(args) => completions::run(&args),
    }
}
pub mod auth;
pub mod batch;
pub mod clean;
pub mod db;
pub mod decode;
pub mod diagnostic;
pub mod diff;
pub mod export;
pub mod history;
pub mod inspect;
pub mod profile;
pub mod replay;
pub mod search_error;
pub mod serve;
pub mod trace;
pub mod whatif;
