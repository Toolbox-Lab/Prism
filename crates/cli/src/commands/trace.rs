use crate::output::trace_tree::TraceTree;
use anyhow::{Context, Result};
use clap::ValueEnum;
use grat_core::network::config::NetworkConfig;
use grat_core::types::trace::ExecutionTrace;
use std::fmt::Write as _;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TraceOutput {
    /// Human-readable execution tree.
    Human,
    /// Full ExecutionTrace as JSON.
    Json,
}

#[derive(Debug, Clone, clap::Args)]
pub struct TraceArgs {
    /// Transaction hash to replay and trace.
    pub tx_hash: String,

    #[arg(long, value_enum, default_value_t = TraceOutput::Human)]
    pub output: TraceOutput,
}

pub async fn run(args: &TraceArgs, config: &NetworkConfig) -> Result<()> {
    let trace = grat_core::replay::replay_transaction(&args.tx_hash, config)
        .await
        .with_context(|| format!("Failed to replay transaction {}", args.tx_hash))?;

    match args.output {
        TraceOutput::Human => print!("{}", render_trace_human(&trace)),
        TraceOutput::Json => println!(
            "{}",
            serde_json::to_string_pretty(&trace)
                .context("Failed to serialize execution trace to JSON")?
        ),
    }

    Ok(())
}

pub fn render_trace_human(trace: &ExecutionTrace) -> String {
    let tree = TraceTree::from_trace(trace);
    let mut out = String::new();

    let _ = writeln!(out, "Execution Trace");
    let _ = writeln!(out, "===============");
    let _ = writeln!(out, "Transaction: {}", trace.tx_hash);
    let _ = writeln!(out, "Network:     {}", trace.network);
    let _ = writeln!(out, "Ledger:      {}", trace.ledger_sequence);
    let _ = writeln!(out, "Invocations: {}", tree.roots.len());
    let _ = writeln!(out, "Diagnostic events: {}", trace.diagnostic_events.len());
    let _ = writeln!(out);
    let _ = writeln!(out, "{}", tree.render());

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use grat_core::types::trace::{
        ContractInvocation, ResourceProfile, StateDiff, TraceId,
    };

    #[test]
    fn human_trace_renders_tree_and_header() {
        let trace = ExecutionTrace {
            tx_hash: "abc".to_string(),
            ledger_sequence: 10,
            network: "testnet".to_string(),
            invocations: vec![ContractInvocation {
                trace_id: TraceId("trace".to_string()),
                contract_id: "CABC".to_string(),
                function_name: "transfer".to_string(),
                arguments: vec!["1".to_string()],
                return_value: None,
                host_calls: Vec::new(),
                sub_invocations: Vec::new(),
                total_cpu_instructions: 0,
                total_memory_bytes: 0,
                is_error: false,
            }],
            state_diff: StateDiff::default(),
            resource_profile: ResourceProfile::default(),
            diagnostic_events: Vec::new(),
            auth_chains: Vec::new(),
        };

        let rendered = render_trace_human(&trace);
        assert!(rendered.contains("Execution Trace"));
        assert!(rendered.contains("CABC.transfer(1)"));
    }
}
