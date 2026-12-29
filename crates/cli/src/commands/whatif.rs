//! `grat whatif` — speculative re-simulation of a historical transaction with
//! overridden arguments, ledger state, resource limits, or signers.
//!
//! Each `--patch` value is a JSON object whose `type` field selects the kind
//! of override. For example:
//!
//! ```text
//! grat whatif TX_HASH \
//!   --patch '{"type":"ModifyArgument","index":0,"new_value":"42"}' \
//!   --patch '{"type":"ModifyResourceLimits","cpu_limit":5000000}'
//! ```

use anyhow::{Context, Result};
use clap::Args;
use grat_core::debugger::whatif::{simulate_whatif, WhatIfPatch, WhatIfResult};
use grat_core::types::config::NetworkConfig;

/// Re-simulate a historical transaction with one or more parameter overrides.
///
/// The transaction is replayed twice — once as it happened on-chain and once
/// with your patches applied — and the results are compared to find the first
/// point of divergence. No network state is modified.
#[derive(Debug, Args)]
pub struct WhatIfArgs {
    /// Transaction hash to re-simulate (64 hex characters).
    #[arg(value_name = "TX_HASH")]
    pub tx_hash: String,

    /// One or more patches to apply before re-simulating.
    ///
    /// Each value is a JSON object with a `type` field that must be one of:
    ///
    ///   `ModifyArgument`      – `{"type":"ModifyArgument","index":0,"new_value":"42"}`
    ///   `ModifyLedgerEntry`   – `{"type":"ModifyLedgerEntry","key":"<b64>","new_value":"<b64 or JSON>"}`
    ///   `ModifyResourceLimits`– `{"type":"ModifyResourceLimits","cpu_limit":5000000}`
    ///   `ModifyAuth`          – `{"type":"ModifyAuth","add_signer":"G..."}`
    #[arg(long, value_name = "JSON", conflicts_with = "modify")]
    pub patch: Vec<String>,

    /// File containing a JSON patch (or array of patches) to apply.
    #[arg(long, short = 'm', value_name = "PATCH_FILE", conflicts_with = "patch")]
    pub modify: Option<std::path::PathBuf>,
}

/// Thin wrapper around the `type`-discriminated JSON representation that lets
/// callers write `{"type":"ModifyArgument",...}` without a Rust enum tag.
#[derive(Debug, serde::Deserialize)]
#[serde(tag = "type")]
enum PatchInput {
    ModifyArgument {
        index: usize,
        new_value: String,
    },
    ModifyLedgerEntry {
        key: String,
        new_value: String,
    },
    ModifyResourceLimits {
        cpu_limit: Option<u64>,
        memory_limit: Option<u64>,
    },
    ModifyAuth {
        add_signer: Option<String>,
        remove_signer: Option<String>,
    },
}

impl From<PatchInput> for WhatIfPatch {
    fn from(p: PatchInput) -> Self {
        match p {
            PatchInput::ModifyArgument { index, new_value } => {
                WhatIfPatch::ModifyArgument { index, new_value }
            }
            PatchInput::ModifyLedgerEntry { key, new_value } => {
                WhatIfPatch::ModifyLedgerEntry { key, new_value }
            }
            PatchInput::ModifyResourceLimits {
                cpu_limit,
                memory_limit,
            } => WhatIfPatch::ModifyResourceLimits {
                cpu_limit,
                memory_limit,
            },
            PatchInput::ModifyAuth {
                add_signer,
                remove_signer,
            } => WhatIfPatch::ModifyAuth {
                add_signer,
                remove_signer,
            },
        }
    }
}

pub async fn run(
    args: WhatIfArgs,
    network: &NetworkConfig,
    output_format: &str,
    save: Option<&str>,
) -> Result<()> {
    let tx_hash = normalise_hash(&args.tx_hash)
        .with_context(|| format!("invalid transaction hash {:?}", args.tx_hash))?;

    let mut raw_patches = args.patch.clone();
    if let Some(path) = &args.modify {
        let contents = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read patch file {}", path.display()))?;
        let value: serde_json::Value = serde_json::from_str(&contents)
            .with_context(|| format!("patch file {} is not valid JSON", path.display()))?;
        match value {
            serde_json::Value::Array(items) => {
                raw_patches.extend(items.into_iter().map(|item| item.to_string()));
            }
            other => raw_patches.push(other.to_string()),
        }
    }
    if raw_patches.is_empty() {
        anyhow::bail!("at least one --patch or --modify is required");
    }

    let patches: Vec<WhatIfPatch> = raw_patches
        .iter()
        .enumerate()
        .map(|(i, raw)| {
            serde_json::from_str::<PatchInput>(raw)
                .with_context(|| format!("patch #{i} is not valid JSON: {raw}"))
                .map(WhatIfPatch::from)
        })
        .collect::<Result<_>>()?;

    eprintln!(
        "what-if simulation of {tx_hash} on {} ({} patch(es))…",
        network.network,
        patches.len()
    );

    let result = simulate_whatif(&tx_hash, &patches, network)
        .await
        .with_context(|| format!("what-if simulation failed for {tx_hash}"))?;

    crate::output::print_whatif_result(&result, patches.len(), output_format)?;

    if let Some(path) = save {
        save_whatif_result(&result, path)?;
        eprintln!("Saved what-if result to {path}");
    }

    Ok(())
}

fn save_whatif_result(result: &WhatIfResult, path: &str) -> Result<()> {
    let json = serde_json::to_string_pretty(result).context("failed to serialise result")?;
    if let Some(parent) = std::path::Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create folder '{}'", parent.display()))?;
        }
    }
    std::fs::write(path, json).with_context(|| format!("failed to write save file '{path}'"))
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

    #[test]
    fn patch_input_deserialises_all_variants() {
        let cases = [
            r#"{"type":"ModifyArgument","index":1,"new_value":"42"}"#,
            r#"{"type":"ModifyLedgerEntry","key":"a==","new_value":"999"}"#,
            r#"{"type":"ModifyResourceLimits","cpu_limit":5000000}"#,
            r#"{"type":"ModifyAuth","add_signer":"GABC","remove_signer":null}"#,
        ];
        for raw in &cases {
            let parsed: Result<PatchInput, _> = serde_json::from_str(raw);
            assert!(parsed.is_ok(), "failed to parse: {raw}\nerr: {parsed:?}");
        }
    }

    #[test]
    fn patch_input_into_whatif_patch_roundtrip() {
        let raw = r#"{"type":"ModifyArgument","index":2,"new_value":"hello"}"#;
        let p: PatchInput = serde_json::from_str(raw).unwrap();
        let wp: WhatIfPatch = p.into();
        assert!(matches!(wp, WhatIfPatch::ModifyArgument { index: 2, .. }));
    }
}
