use anyhow::{Context, Result};
use clap::Args;
use grat_core::replay::replay_transaction;
use grat_core::types::config::NetworkConfig;

use crate::output::{format_trace, OutputFormat};

/// Arguments for `grat replay`.
#[derive(Debug, Args)]
pub struct ReplayArgs {
    /// Transaction hash to replay (64 hex characters).
    #[arg(value_name = "TX_HASH")]
    pub tx_hash: String,

    /// After replaying, open the interactive TUI debugger (requires a TTY).
    #[arg(long, short = 'i')]
    pub interactive: bool,
}

pub async fn run(
    args: ReplayArgs,
    network: &NetworkConfig,
    output_format: &str,
    quiet: &bool,
) -> Result<()> {
    let tx_hash = normalise_hash(&args.tx_hash)
        .with_context(|| format!("invalid transaction hash {:?}", args.tx_hash))?;

    if args.interactive {
        if OutputFormat::parse(output_format) != OutputFormat::Human {
            anyhow::bail!(
                "--interactive requires human output; use `grat trace` for {output_format} output"
            );
        }
        if !*quiet {
            eprintln!("Launching interactive TUI debugger for {tx_hash}…");
        }
        crate::tui::app::launch(&tx_hash, network).await?;
        return Ok(());
    }

    eprintln!("Replaying {tx_hash} on {}…", network.network);

    let trace = replay_transaction(&tx_hash, network)
        .await
        .with_context(|| format!("failed to replay transaction {tx_hash}"))?;

    println!("{}", format_trace(&trace, output_format)?);

    Ok(())
}

fn normalise_hash(hash: &str) -> Result<String> {
    let trimmed = hash.trim();
    anyhow::ensure!(
        trimmed.len() == 64 && trimmed.chars().all(|c| c.is_ascii_hexdigit()),
        "expected 64 hex characters, got {:?}",
        trimmed
    );
    Ok(trimmed.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalise_accepts_valid_hash() {
        let h = "AB".repeat(32);
        assert_eq!(normalise_hash(&h).unwrap(), "ab".repeat(32));
    }

    #[test]
    fn normalise_rejects_bad_hash() {
        assert!(normalise_hash("too-short").is_err());
        assert!(normalise_hash(&"gg".repeat(32)).is_err());
    }
}
