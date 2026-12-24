use clap::Parser;
use grat_cli::{run, Cli};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("grat_cli=info,warn")),
        )
        .init();

    run(Cli::parse()).await
//! Grat CLI — Soroban Transaction Debugger.

mod commands;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "grat",
    about = "Soroban Transaction Debugger — from cryptic error to root cause in one command.",
    version
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Replay a historical transaction offline.
    Replay(commands::replay::ReplayArgs),

    /// Re-simulate a transaction with overridden arguments, state, or limits.
    Whatif(commands::whatif::WhatIfArgs),

    /// Export a transaction as a standalone regression test or JSON trace.
    Export(commands::export::ExportArgs),
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();

    match &cli.command {
        Command::Replay(args) => commands::replay::run(args).await,
        Command::Whatif(args) => commands::whatif::run(args).await,
        Command::Export(args) => commands::export::run(args).await,
    }
}
