use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use grat::tui::TuiApp;
use grat_core::network::config::resolve_network;
use grat_core::replay::replay_transaction;
use grat_core::types::trace::{ContractInvocation, ExecutionTrace};

#[derive(Debug, Parser)]
#[command(
    name = "grat",
    version,
    about = "Soroban Transaction Debugger — From cryptic error to root cause in one command."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Replay a recorded transaction and browse its execution trace.
    Replay(ReplayArgs),
}

#[derive(Debug, Args)]
struct ReplayArgs {
    /// Hash of the transaction to replay.
    tx_hash: String,

    /// Launch the interactive terminal user interface after replay reconstruction.
    #[arg(long)]
    interactive: bool,

    /// Network to replay against: mainnet, testnet, futurenet, local, or an RPC URL.
    #[arg(long, default_value = "testnet")]
    network: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Replay(args) => run_replay(args).await,
    }
}

async fn run_replay(args: ReplayArgs) -> Result<()> {
    let network_selector = args.network.trim();
    if network_selector.is_empty() {
        bail!("--network must not be empty");
    }
    let network = resolve_network(network_selector);
    let trace = replay_transaction(&args.tx_hash, &network)
        .await
        .with_context(|| format!("failed to replay transaction {}", args.tx_hash))?;

    if args.interactive {
        TuiApp::new(trace)
            .run()
            .context("interactive replay TUI failed")?;
    } else {
        print_trace_summary(&trace);
    }

    Ok(())
}

fn print_trace_summary(trace: &ExecutionTrace) {
    println!("Transaction: {}", trace.tx_hash);
    println!("Network: {} (ledger {})", trace.network, trace.ledger_sequence);
    println!(
        "Resources: CPU {} instructions, memory {} bytes",
        trace.resource_profile.total_cpu, trace.resource_profile.total_memory
    );
    println!("Invocations:");
    print_invocations(&trace.invocations, 0);
}

fn print_invocations(invocations: &[ContractInvocation], depth: usize) {
    for invocation in invocations {
        println!(
            "{}{}::{} (CPU {}, memory {} bytes)",
            "  ".repeat(depth),
            invocation.contract_id,
            invocation.function_name,
            invocation.total_cpu_instructions,
            invocation.total_memory_bytes
        );
        print_invocations(&invocation.sub_invocations, depth + 1);
    }
}
