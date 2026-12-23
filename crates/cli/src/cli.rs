use crate::commands::diff::DiffArgs;
use crate::commands::inspect::InspectArgs;
use crate::commands::profile::ProfileArgs;
use crate::commands::trace::TraceArgs;
use crate::commands::{diff, inspect, profile, resolve_network_config, trace};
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

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Clone, Args)]
pub struct NetworkArgs {
    #[arg(
        long,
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
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Fetch and display transaction metadata without replaying execution.
    Inspect(InspectArgs),

    /// Replay a transaction and render its cross-contract execution trace tree.
    Trace(TraceArgs),

    /// Replay a transaction and report resource usage, limits, and hotspots.
    Profile(ProfileArgs),

    /// Replay a transaction and display its ledger state diff.
    Diff(DiffArgs),
}

pub async fn run(cli: Cli) -> Result<()> {
    let config = resolve_network_config(&cli.network.network, cli.network.rpc_url.as_deref())?;

    match &cli.command {
        Command::Inspect(args) => inspect::run(args, &config).await,
        Command::Trace(args) => trace::run(args, &config).await,
        Command::Profile(args) => profile::run(args, &config).await,
        Command::Diff(args) => diff::run(args, &config).await,
    }
}
