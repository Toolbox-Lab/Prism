//! `grat export` — capture a historical transaction and emit a standalone
//! Rust integration test that reproduces it offline, plus an optional JSON
//! trace/report fixture.
//!
//! # Examples
//!
//! ```text
//! # Export a Rust regression test for a failed testnet transaction:
//! grat export TX_HASH --outcome failure --out ./tests/
//!
//! # Export a JSON fixture as well:
//! grat export TX_HASH --outcome success --format json --out report.json
//! ```

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{Args, ValueEnum};
use colored::Colorize;
use grat_core::replay::export::{
    normalize_tx_hash, render_test_case, ExpectedOutcome, TestCaseSpec,
};
use grat_core::replay::replay_transaction;
use grat_core::replay::state::reconstruct_state;
use grat_core::types::config::NetworkConfig;

/// Export a captured transaction as a regression test fixture or JSON report.
///
/// The command reconstructs the ledger state at the time the transaction ran
/// and renders a self-contained file you can drop into a test suite. No
/// network state is modified.
#[derive(Debug, Args)]
pub struct ExportArgs {
    /// Transaction hash to export (64 hex characters).
    #[arg(value_name = "TX_HASH")]
    pub tx_hash: String,

    /// Network the transaction was submitted to.
    ///
    /// Accepts `mainnet`, `testnet`, `futurenet`, `local`, or a custom RPC URL.
    #[arg(long, short = 'n', default_value = "testnet", value_name = "NETWORK")]
    pub network: String,

    /// Whether the transaction succeeded or failed on-chain.
    ///
    /// This controls the assertion inside the generated Rust test.
    #[arg(long, default_value = "success", value_name = "OUTCOME")]
    pub outcome: Outcome,

    /// Output format.
    ///
    /// `rust`  — a `.rs` regression test file (default)
    /// `json`  — the full ExportedTestCase metadata as JSON
    /// `trace` — the full ExecutionTrace JSON (requires a live replay)
    #[arg(long, default_value = "rust", value_name = "FORMAT")]
    pub format: OutputFormat,

    /// Where to write the output.
    ///
    /// For `rust` and `trace` formats this may be a directory (the file is
    /// named automatically) or a full file path. For `json` it defaults to
    /// stdout when omitted.
    #[arg(long, short = 'o', value_name = "PATH")]
    pub out: Option<PathBuf>,

    /// Print the generated source to stdout as well, even when `--out` is set.
    #[arg(long)]
    pub print: bool,
}

/// Whether the on-chain transaction succeeded or failed.
#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Failure,
}

impl From<Outcome> for ExpectedOutcome {
    fn from(o: Outcome) -> Self {
        match o {
            Outcome::Success => ExpectedOutcome::Success,
            Outcome::Failure => ExpectedOutcome::Failure,
        }
    }
}

/// The serialisation format for the exported output.
#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum OutputFormat {
    Rust,
    Json,
    Trace,
}

pub async fn run(args: &ExportArgs) -> Result<()> {
    let network = NetworkConfig::for_network(
        args.network
            .parse()
            .with_context(|| format!("invalid network {:?}", args.network))?,
    );

    let tx_hash = normalize_tx_hash(&args.tx_hash)
        .with_context(|| format!("invalid transaction hash {:?}", args.tx_hash))?;

    eprintln!(
        "{} exporting {} from {} as {:?}…",
        "→".cyan(),
        tx_hash.dimmed(),
        network.network,
        args.format
    );

    match args.format {
        OutputFormat::Rust | OutputFormat::Json => {
            run_rust_or_json(args, &tx_hash, &network).await
        }
        OutputFormat::Trace => run_trace(args, &tx_hash, &network).await,
    }
}

async fn run_rust_or_json(
    args: &ExportArgs,
    tx_hash: &str,
    network: &NetworkConfig,
) -> Result<()> {
    let ledger_state = reconstruct_state(tx_hash, network)
        .await
        .with_context(|| format!("failed to reconstruct ledger state for {tx_hash}"))?;

    let spec = TestCaseSpec {
        tx_hash,
        network: &network.network.to_string(),
        expected: args.outcome.into(),
        state: &ledger_state,
    };

    let exported = render_test_case(&spec)
        .with_context(|| format!("failed to render test case for {tx_hash}"))?;

    match args.format {
        OutputFormat::Rust => {
            let content = exported.source.as_str();
            if args.print {
                print!("{content}");
            }
            match &args.out {
                None => print!("{content}"),
                Some(out_path) => {
                    let dest = resolve_output_path(out_path, &exported.file_name)?;
                    fs::write(&dest, content)
                        .with_context(|| format!("failed to write {}", dest.display()))?;
                    eprintln!(
                        "{} wrote Rust regression test → {}",
                        "✔".green(),
                        dest.display()
                    );
                    eprintln!(
                        "  test name: {}  ({} ledger entr{}, {} auth entr{})",
                        exported.test_name,
                        exported.ledger_entries,
                        if exported.ledger_entries == 1 {
                            "y"
                        } else {
                            "ies"
                        },
                        exported.auth_entries,
                        if exported.auth_entries == 1 {
                            "y"
                        } else {
                            "ies"
                        },
                    );
                }
            }
        }
        OutputFormat::Json => {
            let json = serde_json::to_string_pretty(&exported)
                .context("failed to serialise exported test case")?;
            match &args.out {
                None => println!("{json}"),
                Some(out_path) => {
                    let dest = if out_path.extension().is_some() {
                        out_path.clone()
                    } else {
                        out_path.join(format!("{}.json", exported.tx_hash))
                    };
                    fs::write(&dest, &json)
                        .with_context(|| format!("failed to write {}", dest.display()))?;
                    eprintln!("{} wrote JSON → {}", "✔".green(), dest.display());
                    if args.print {
                        println!("{json}");
                    }
                }
            }
        }
        OutputFormat::Trace => unreachable!(),
    }

    Ok(())
}

async fn run_trace(args: &ExportArgs, tx_hash: &str, network: &NetworkConfig) -> Result<()> {
    let trace = replay_transaction(tx_hash, network)
        .await
        .with_context(|| format!("failed to replay transaction {tx_hash}"))?;

    let json = serde_json::to_string_pretty(&trace).context("failed to serialise trace")?;

    match &args.out {
        None => println!("{json}"),
        Some(out_path) => {
            let default_name = format!("trace_{tx_hash}.json");
            let dest = resolve_output_path(out_path, &default_name)?;
            fs::write(&dest, &json)
                .with_context(|| format!("failed to write {}", dest.display()))?;
            eprintln!("{} wrote trace → {}", "✔".green(), dest.display());
            if args.print {
                println!("{json}");
            }
        }
    }

    Ok(())
}

/// If `out` is a directory, join with `default_name`; otherwise use `out` as-is.
/// Creates any missing parent directories.
fn resolve_output_path(out: &Path, default_name: &str) -> Result<PathBuf> {
    let dest = if out.is_dir() {
        out.join(default_name)
    } else {
        out.to_path_buf()
    };

    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create directory {}", parent.display()))?;
        }
    }

    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---------------------------------------------------------------------------
    // resolve_output_path
    // ---------------------------------------------------------------------------

    #[test]
    fn resolve_uses_default_name_inside_directory() {
        let dir = tempfile::tempdir().expect("temp dir");
        let dest = resolve_output_path(dir.path(), "my_test.rs").unwrap();
        assert_eq!(dest, dir.path().join("my_test.rs"));
    }

    #[test]
    fn resolve_keeps_explicit_file_path() {
        let dir = tempfile::tempdir().expect("temp dir");
        let explicit = dir.path().join("custom.rs");
        let dest = resolve_output_path(&explicit, "ignored.rs").unwrap();
        assert_eq!(dest, explicit);
    }

    #[test]
    fn resolve_creates_missing_parent_directories() {
        let dir = tempfile::tempdir().expect("temp dir");
        let nested = dir.path().join("a/b/c/test.rs");
        resolve_output_path(&nested, "irrelevant.rs").unwrap();
        assert!(dir.path().join("a/b/c").is_dir());
    }

    // ---------------------------------------------------------------------------
    // Outcome → ExpectedOutcome conversion
    // ---------------------------------------------------------------------------

    #[test]
    fn outcome_converts_to_expected_outcome() {
        assert_eq!(
            ExpectedOutcome::from(Outcome::Success),
            ExpectedOutcome::Success
        );
        assert_eq!(
            ExpectedOutcome::from(Outcome::Failure),
            ExpectedOutcome::Failure
        );
    }
}
