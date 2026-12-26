use std::time::Duration;

use clap::Args;
use grat_core::cache::store::{CacheCategory, CacheStore};
use grat_core::decode::decode_context::DecodeContext;
use grat_core::decode::raw_xdr::{decode_raw_xdr, parse_raw_input};
use grat_core::decode::{find_deepest_error, MultiOpDecoder};
use grat_core::rpc::client::TransactionStatus;
use grat_core::rpc::SorobanRpcClient;
use grat_core::types::config::NetworkConfig;
use grat_core::types::report::{DiagnosticReport, Severity};
use grat_core::xdr::codec::XdrCodec;
use indicatif::ProgressBar;
use serde_json::Value;
use stellar_xdr::curr::{DiagnosticEvent, TransactionMeta};

#[derive(Debug, Args)]
pub struct DecodeArgs {
    /// Transaction hash to look up, or base64-encoded XDR for an offline decode
    #[arg(value_name = "TX_HASH|XDR")]
    pub tx_hash: String,

    /// Treat the input as raw base64 XDR (envelope, result and/or meta, separated
    /// by spaces or commas) and decode it offline without network calls
    #[arg(long)]
    pub raw: bool,

    /// Print a one-line summary per operation (same as --output short)
    #[arg(long)]
    pub short: bool,

    /// Save the JSON report to this path
    #[arg(long)]
    pub save: Option<String>,
}

pub(crate) struct DecodedInput {
    pub(crate) reports: Vec<DiagnosticReport>,
    pub(crate) is_raw: bool,
}

/// Decode one command-line input, which may be a transaction hash or raw XDR.
pub async fn run(
    args: DecodeArgs,
    network: &NetworkConfig,
    output_format: &str,
    save: Option<&str>,
) -> anyhow::Result<()> {
    run_with_options(args, network, output_format, save, false).await
}

/// Decode one input with explicit offline handling, used by the CLI dispatcher.
pub async fn run_with_options(
    args: DecodeArgs,
    network: &NetworkConfig,
    output_format: &str,
    save: Option<&str>,
    offline: bool,
) -> anyhow::Result<()> {
    let save = args.save.as_deref().or(save);
    let effective_output = if args.short { "short" } else { output_format };
    let input = args.tx_hash.trim();

    // Only show a spinner when a network/cache lookup is actually possible.
    let spinner = if args.raw || parse_raw_input(input).is_ok() {
        None
    } else {
        let spinner = ProgressBar::new_spinner();
        spinner.set_message(format!(
            "Fetching transaction {}...",
            display_input(input, 16)
        ));
        spinner.enable_steady_tick(Duration::from_millis(100));
        Some(spinner)
    };

    let decoded = decode_input(input, network, offline, args.raw).await;
    if let Some(spinner) = spinner {
        // Clear before printing either a report or an error so neither overlaps
        // a half-drawn spinner line.
        spinner.finish_and_clear();
    }
    let decoded = decoded?;

    if !decoded.is_raw {
        if let Err(error) = crate::commands::history::append_to_history(input) {
            eprintln!("Warning: failed to update command history: {error}");
        }
    }

    crate::output::print_diagnostic_reports(&decoded.reports, effective_output)?;

    if let Some(path) = save {
        save_reports(&decoded.reports, path)?;
        eprintln!("Saved report to {path}");
    }

    Ok(())
}

/// Decode a transaction hash or raw XDR input into diagnostic reports.
///
/// Raw XDR is detected automatically unless `force_raw` is set; the detection
/// keeps transaction hashes on the RPC/cache path and sends everything else to
/// the offline XDR decoder.
pub(crate) async fn decode_input(
    input: &str,
    network: &NetworkConfig,
    offline: bool,
    force_raw: bool,
) -> anyhow::Result<DecodedInput> {
    let input = input.trim();
    if input.is_empty() {
        anyhow::bail!("No transaction hash or raw XDR provided");
    }

    if force_raw || parse_raw_input(input).is_ok() {
        return Ok(DecodedInput {
            reports: decode_raw(input)?,
            is_raw: true,
        });
    }

    if is_tx_hash(input) || !looks_like_raw_xdr(input) {
        let tx_data = fetch_transaction_data(input, network, offline).await?;
        let reports = decode_transaction_data(input, &tx_data, network, offline).await?;
        return Ok(DecodedInput {
            reports,
            is_raw: false,
        });
    }

    Ok(DecodedInput {
        reports: decode_raw(input)?,
        is_raw: true,
    })
}

fn is_tx_hash(input: &str) -> bool {
    input.len() == 64 && input.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Whether an input looks like base64 XDR rather than a transaction hash. Used
/// only to decide which error path to report when raw parsing fails.
fn looks_like_raw_xdr(input: &str) -> bool {
    if input.contains(',') || input.split_whitespace().count() > 1 {
        return true;
    }
    if is_tx_hash(input) {
        return false;
    }
    input.len() >= 16
        && input.len() % 4 == 0
        && input
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='))
}

/// Decode raw base64 XDR locally. No network calls are made.
fn decode_raw(input: &str) -> anyhow::Result<Vec<DiagnosticReport>> {
    decode_raw_xdr(input).map_err(|error| anyhow::anyhow!("Could not decode raw XDR: {error}"))
}

async fn fetch_transaction_data(
    tx_hash: &str,
    network: &NetworkConfig,
    offline: bool,
) -> anyhow::Result<Value> {
    let cache = if network.no_cache {
        None
    } else {
        cache_store()
    };

    if let Some(store) = &cache {
        match store.get(CacheCategory::TransactionResult, tx_hash, None) {
            Ok(Some(bytes)) => match serde_json::from_slice::<Value>(&bytes) {
                Ok(tx_data) => return Ok(tx_data),
                Err(error) => {
                    tracing::debug!(%error, tx_hash, "Ignoring unreadable cached transaction");
                }
            },
            Ok(None) => {}
            Err(error) => {
                tracing::debug!(%error, tx_hash, "Failed to read cached transaction");
            }
        }
    }

    if offline {
        let reason = if network.no_cache {
            "local cache is disabled by --no-cache"
        } else {
            "transaction is not in the local cache"
        };
        anyhow::bail!("Cannot decode transaction {tx_hash} while offline: {reason}");
    }

    let rpc = SorobanRpcClient::new(network);
    let response = rpc
        .get_transaction(tx_hash)
        .await
        .map_err(|error| anyhow::anyhow!("Failed to fetch transaction {tx_hash}: {error}"))?;
    if matches!(response.status, TransactionStatus::NotFound) {
        anyhow::bail!("Transaction {tx_hash} was not found on the configured network");
    }

    let tx_data = serde_json::to_value(&response)
        .map_err(|error| anyhow::anyhow!("Failed to serialize transaction data: {error}"))?;

    if let Some(store) = &cache {
        match serde_json::to_vec(&tx_data) {
            Ok(bytes) => {
                if let Err(error) =
                    store.put(CacheCategory::TransactionResult, tx_hash, &bytes, None)
                {
                    tracing::debug!(%error, tx_hash, "Failed to cache transaction");
                }
            }
            Err(error) => {
                tracing::debug!(%error, tx_hash, "Failed to serialize cached transaction");
            }
        }
    }

    Ok(tx_data)
}

fn cache_store() -> Option<CacheStore> {
    match CacheStore::default_location() {
        Ok(store) => Some(store),
        Err(error) => {
            tracing::debug!(%error, "Local cache unavailable");
            None
        }
    }
}

async fn decode_transaction_data(
    tx_hash: &str,
    tx_data: &Value,
    network: &NetworkConfig,
    offline: bool,
) -> anyhow::Result<Vec<DiagnosticReport>> {
    let mut reports = MultiOpDecoder::new()
        .decode_transaction(tx_data)
        .map_err(|error| anyhow::anyhow!("Failed to decode transaction {tx_hash}: {error}"))?;
    resolve_contract_errors(&mut reports, tx_data, network, offline).await;
    Ok(reports)
}

/// Attach contract-specific error names/docs resolved from the failing contract's
/// WASM metadata, when the transaction's diagnostic events carry a contract error.
async fn resolve_contract_errors(
    reports: &mut [DiagnosticReport],
    tx_data: &Value,
    network: &NetworkConfig,
    offline: bool,
) {
    if !reports.iter().any(is_failure_report) {
        return;
    }
    let events = diagnostic_events(tx_data);
    if events.is_empty() {
        return;
    }
    let Some(deepest) = find_deepest_error(&events) else {
        return;
    };
    let Some(error_code) = deepest.error_code else {
        return;
    };
    let contract_address = deepest.contract_address;

    if offline && !contract_wasm_is_cached(&contract_address, network) {
        return;
    }

    let context = DecodeContext::builder().network(network.clone()).build();
    let Ok(contract_error) =
        grat_core::decode::contract_error::resolve(&contract_address, error_code, &context).await
    else {
        return;
    };
    if contract_error.error_name.is_none() && contract_error.doc_comment.is_none() {
        return;
    }

    let target = reports
        .iter()
        .position(|report| {
            is_failure_report(report)
                && report.failing_contract_id.as_deref() == Some(contract_address.as_str())
        })
        .or_else(|| reports.iter().position(is_failure_report));
    let Some(index) = target else {
        return;
    };

    let mut detail =
        format!("\n\nContract error: contract {contract_address} returned error code {error_code}");
    if let Some(name) = &contract_error.error_name {
        detail.push_str(&format!(" ({name})"));
    }
    if let Some(doc) = &contract_error.doc_comment {
        let doc = doc.trim();
        if !doc.is_empty() {
            detail.push_str(&format!(" — {doc}"));
        }
    }

    let report = &mut reports[index];
    report.error_code = error_code;
    if report.failing_contract_id.is_none() {
        report.failing_contract_id = Some(contract_address);
    }
    if !report
        .detailed_explanation
        .contains("Contract error: contract")
    {
        report.detailed_explanation.push_str(&detail);
    }
    report.contract_error = Some(contract_error);
}

fn is_failure_report(report: &DiagnosticReport) -> bool {
    matches!(report.severity, Severity::Error | Severity::Fatal)
}

fn contract_wasm_is_cached(contract_address: &str, network: &NetworkConfig) -> bool {
    if network.no_cache {
        return false;
    }
    let Some(store) = cache_store() else {
        return false;
    };
    // Matches the cache key ContractErrorResolver uses for WASM blobs.
    store.contains(
        CacheCategory::WasmBlob,
        &format!("{contract_address}_spec"),
        None,
    )
}

fn diagnostic_events(tx_data: &Value) -> Vec<DiagnosticEvent> {
    let Some(meta_xdr) = tx_data.get("resultMetaXdr").and_then(Value::as_str) else {
        return Vec::new();
    };
    let Ok(meta) = TransactionMeta::from_xdr_base64(meta_xdr) else {
        return Vec::new();
    };
    match meta {
        TransactionMeta::V3(meta) => meta
            .soroban_meta
            .map(|soroban| soroban.diagnostic_events.iter().cloned().collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Shorten long inputs (raw XDR) while keeping transaction hashes intact.
fn display_input(input: &str, max_chars: usize) -> String {
    let mut chars = input.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}...")
    } else {
        prefix
    }
}

/// Write the reports as pretty-printed JSON, creating parent folders if needed.
fn save_reports(reports: &[DiagnosticReport], path: &str) -> anyhow::Result<()> {
    let json = serde_json::to_string_pretty(reports)?;
    if let Some(parent) = std::path::Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|error| {
                anyhow::anyhow!("Failed to create folder '{}': {error}", parent.display())
            })?;
        }
    }
    std::fs::write(path, json)
        .map_err(|error| anyhow::anyhow!("Failed to write save file '{path}': {error}"))
}

#[cfg(test)]
mod tests {
    use super::{decode_raw, display_input, is_tx_hash, looks_like_raw_xdr, save_reports};
    use grat_core::types::report::DiagnosticReport;

    #[test]
    fn raw_input_that_is_not_xdr_is_rejected_with_context() {
        let message = decode_raw("AAAA").unwrap_err().to_string();

        assert!(message.starts_with("Could not decode raw XDR"), "{message}");
        assert!(message.contains("not a TransactionEnvelope"), "{message}");
    }

    #[test]
    fn raw_input_that_is_not_base64_is_rejected() {
        let message = decode_raw("%%%").unwrap_err().to_string();

        assert!(message.contains("Base64"), "{message}");
    }

    #[test]
    fn recognizes_transaction_hash_and_raw_shapes() {
        let hash = "ab".repeat(32);
        assert!(is_tx_hash(&hash));
        assert!(!is_tx_hash("not-a-hash"));
        assert!(!looks_like_raw_xdr(&hash));
        assert!(!looks_like_raw_xdr("AAAA"));
        assert!(looks_like_raw_xdr("AAAA,BBBB"));
        assert!(looks_like_raw_xdr("AAAA BBBB"));
    }

    #[test]
    fn display_input_truncates_only_long_values() {
        assert_eq!(display_input("abc", 16), "abc");
        assert_eq!(
            display_input("abcdefghijklmnopq", 16),
            "abcdefghijklmnop..."
        );
    }

    #[test]
    fn save_creates_missing_parent_folders() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir
            .path()
            .join("nested")
            .join("reports")
            .join("decode.json");
        let report = DiagnosticReport::new(
            "Transaction",
            0,
            "TxBadSeq",
            "Transaction failed with TxBadSeq",
        );

        save_reports(&[report], path.to_str().unwrap()).unwrap();

        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved[0]["error_name"], "TxBadSeq");
    }
}
