use crate::commands::batch::BatchArgs;
use crate::commands::decode::DecodeArgs;
use crate::commands::diff::DiffArgs;
use crate::commands::export::ExportArgs;
use crate::commands::inspect::InspectArgs;
use crate::commands::profile::ProfileArgs;
use crate::commands::replay::ReplayArgs;
use crate::commands::trace::TraceArgs;
use crate::commands::whatif::WhatIfArgs;
use crate::commands::{
    batch, decode, diff, export, inspect, profile, replay, resolve_network_config_with_passphrase,
    trace, whatif,
};
use anyhow::Result;
use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "grat",
    version = grat_core::VERSION,
    about = "Soroban transaction debugger — from cryptic error to root cause in one command."
)]
pub struct Cli {
    #[command(flatten)]
    pub network: NetworkArgs,

    #[command(flatten)]
    pub global: GlobalArgs,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Clone, Args)]
pub struct NetworkArgs {
    #[arg(
        long,
        short = 'n',
        global = true,
        default_value = "testnet",
        env = "GRAT_NETWORK",
        help = "Network to target (mainnet, testnet, futurenet, local, or a custom RPC URL)"
    )]
    pub network: String,

    #[arg(
        long,
        global = true,
        env = "GRAT_RPC_URL",
        help = "Override the network's Soroban RPC endpoint"
    )]
    pub rpc_url: Option<String>,

    #[arg(
        long,
        global = true,
        env = "GRAT_NETWORK_PASSPHRASE",
        help = "Explicit network passphrase for custom RPC URL network selectors"
    )]
    pub network_passphrase: Option<String>,
}

#[derive(Debug, Clone, Args)]
pub struct GlobalArgs {
    #[arg(long, help = "Decode using only the local cache and never call RPC")]
    pub offline: bool,

    #[arg(long = "no-color", help = "Disable colored output")]
    pub no_color: bool,

    #[arg(
        long,
        default_value = "human",
        help = "Output format (human, json, short, compact)"
    )]
    pub output: String,

    #[arg(long, help = "Save the JSON report to this path")]
    pub save: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Decode a transaction hash or raw XDR into diagnostic reports.
    Decode(DecodeArgs),

    /// Decode a batch of transaction hashes or raw XDR inputs.
    Batch(BatchArgs),

    /// Fetch and display transaction metadata without replaying execution.
    Inspect(InspectArgs),

    /// Replay a transaction offline and render its outline.
    Replay(ReplayArgs),

    /// Re-simulate a transaction with overridden arguments, state, or limits.
    Whatif(WhatIfArgs),

    /// Export a transaction as a standalone regression test or JSON trace.
    Export(ExportArgs),

    /// Replay a transaction and render its cross-contract execution trace tree.
    Trace(TraceArgs),

    /// Replay a transaction and report resource usage, limits, and hotspots.
    Profile(ProfileArgs),

    /// Replay a transaction and display its ledger state diff.
    Diff(DiffArgs),
}

pub async fn run(cli: Cli) -> Result<()> {
    let Cli {
        network,
        global,
        command,
    } = cli;
    let config = resolve_network_config_with_passphrase(
        &network.network,
        network.rpc_url.as_deref(),
        network.network_passphrase.as_deref(),
    )?;
    let _ = global.no_color;

    match command {
        Command::Decode(args) => {
            decode::run_with_options(
                args,
                &config,
                &global.output,
                global.save.as_deref(),
                global.offline,
            )
            .await
        }
        Command::Batch(args) => {
            batch::run_with_options(
                args,
                &config,
                &global.output,
                global.save.as_deref(),
                global.offline,
            )
            .await
        }
        Command::Inspect(args) => inspect::run(&args, &config).await,
        Command::Replay(args) => replay::run(&args, &config).await,
        Command::Whatif(args) => whatif::run(&args, &config).await,
        Command::Export(args) => export::run(&args, &config).await,
        Command::Trace(args) => trace::run(&args, &config).await,
        Command::Profile(args) => profile::run(&args, &config).await,
        Command::Diff(args) => diff::run(&args, &config).await,
    }
}
