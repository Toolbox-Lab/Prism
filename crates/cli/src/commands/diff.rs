use anyhow::{Context, Result};
use clap::ValueEnum;
use grat_core::decode::auth::scval_to_readable_string;
use grat_core::network::config::NetworkConfig;
use grat_core::types::trace::{DiffChangeType, LedgerEntryDiff, StateDiff};
use grat_core::xdr::codec::XdrCodec;
use grat_core::xdr::diff::diff_contract_data;
use std::fmt::Write as _;
use stellar_xdr::curr::{
    LedgerEntry, LedgerEntryData, LedgerKey, Limits, ReadXdr, ScVal,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum DiffOutput {
    /// Human-readable state changes.
    Human,
    /// Machine-readable StateDiff JSON.
    Json,
}

#[derive(Debug, Clone, clap::Args)]
pub struct DiffArgs {
    /// Transaction hash to replay and diff.
    pub tx_hash: String,

    #[arg(long, value_enum, default_value_t = DiffOutput::Human)]
    pub output: DiffOutput,

    /// Show raw hex XDR values instead of decoded entry summaries.
    #[arg(long)]
    pub xdr: bool,
}

pub async fn run(args: &DiffArgs, config: &NetworkConfig) -> Result<()> {
    let trace = grat_core::replay::replay_transaction(&args.tx_hash, config)
        .await
        .with_context(|| format!("Failed to replay transaction {}", args.tx_hash))?;

    println!(
        "{}",
        render_state_diff(&trace.state_diff, args.output, args.xdr)
    );
    Ok(())
}

pub fn render_state_diff(diff: &StateDiff, output: DiffOutput, show_xdr: bool) -> String {
    match output {
        DiffOutput::Human => render_state_diff_human(diff, show_xdr),
        DiffOutput::Json => serde_json::to_string_pretty(diff)
            .unwrap_or_else(|error| format!("{{\"error\":\"{error}\"}}")),
    }
}

pub fn render_state_diff_human(diff: &StateDiff, show_xdr: bool) -> String {
    let created = count_changes(diff, |change| matches!(change, DiffChangeType::Created));
    let updated = count_changes(diff, |change| matches!(change, DiffChangeType::Updated));
    let deleted = count_changes(diff, |change| matches!(change, DiffChangeType::Deleted));
    let unchanged = count_changes(diff, |change| matches!(change, DiffChangeType::Unchanged));


    let mut out = String::new();
    let _ = writeln!(out, "Ledger State Diff");
    let _ = writeln!(out, "=================");
    let _ = writeln!(
        out,
        "Created: {created}  Updated: {updated}  Deleted: {deleted}  Unchanged: {unchanged}"
    );

    let changed_entries: Vec<&LedgerEntryDiff> = diff
        .entries
        .iter()
        .filter(|entry| !matches!(&entry.change_type, DiffChangeType::Unchanged))
        .collect();

    if changed_entries.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "No ledger state changes.");
        return out;
    }

    for entry in changed_entries {
        let _ = writeln!(out);
        let (symbol, label) = match &entry.change_type {
            DiffChangeType::Created => ("+", "CREATED"),
            DiffChangeType::Updated => ("~", "UPDATED"),
            DiffChangeType::Deleted => ("-", "DELETED"),
            DiffChangeType::Unchanged => ("=", "UNCHANGED"),
        };
        let _ = writeln!(out, "{symbol} {label} {}", describe_key(&entry.key));

        match &entry.change_type {
            DiffChangeType::Created => {
                if let Some(after) = &entry.after {
                    let _ = writeln!(out, "    after:  {}", describe_value(after, show_xdr));
                }
            }
            DiffChangeType::Updated => {
                if let Some(before) = &entry.before {
                    let _ = writeln!(out, "    before: {}", describe_value(before, show_xdr));
                }
                if let Some(after) = &entry.after {
                    let _ = writeln!(out, "    after:  {}", describe_value(after, show_xdr));
                }
                if !show_xdr {
                    render_structural_changes(&mut out, entry);
                }
            }
            DiffChangeType::Deleted => {
                if let Some(before) = &entry.before {
                    let _ = writeln!(out, "    before: {}", describe_value(before, show_xdr));
                }
            }
            DiffChangeType::Unchanged => {}
        }
    }

    out
}

fn count_changes(
    diff: &StateDiff,
    predicate: impl Fn(&DiffChangeType) -> bool,
) -> usize {
    diff.entries
        .iter()
        .filter(|entry| predicate(&entry.change_type))
        .count()
}

fn render_structural_changes(out: &mut String, entry: &LedgerEntryDiff) {
    let (Some(before), Some(after)) = (entry.before.as_deref(), entry.after.as_deref()) else {
        return;
    };
    let (Some(old_data), Some(new_data)) = (decode_contract_data(before), decode_contract_data(after))
    else {
        return;
    };

    let structural = diff_contract_data(&old_data, &new_data);
    for change in structural.entries {
        let label = match change.change_type {
            DiffChangeType::Created => "created",
            DiffChangeType::Updated => "updated",
            DiffChangeType::Deleted => "deleted",
            DiffChangeType::Unchanged => "unchanged",
        };
        let before = change.before.as_deref().unwrap_or("<absent>");
        let after = change.after.as_deref().unwrap_or("<absent>");
        let _ = writeln!(
            out,
            "    [{label}] {}: {before} -> {after}",
            change.key
        );
    }
}

fn decode_contract_data(hex_xdr: &str) -> Option<stellar_xdr::curr::ContractDataEntry> {
    let bytes = hex::decode(hex_xdr).ok()?;
    let entry = LedgerEntry::from_xdr(&bytes, Limits::none()).ok()?;
    match entry.data {
        LedgerEntryData::ContractData(data) => Some(data),
        _ => None,
    }
}

fn describe_key(key: &str) -> String {
    match <LedgerKey as XdrCodec>::from_xdr_base64(key) {
        Ok(ledger_key) => match ledger_key {
            LedgerKey::ContractData(data) => format!(
                "contract_data {} [{}] key={}",
                scval_to_readable_string(&ScVal::Address(data.contract)),
                format_durability(&data.durability),
                scval_to_readable_string(&data.key)
            ),
            LedgerKey::ContractCode(code) => format!("contract_code {}", hex::encode(code.hash.0)),
            LedgerKey::Account(account) => format!("account {:?}", account.account_id),
            LedgerKey::Trustline(trustline) => {
                format!("trustline {:?}", trustline.account_id)
            }
            LedgerKey::Ttl(ttl) => format!("ttl {}", hex::encode(ttl.key_hash.0)),
            other => format!("{other:?}"),
        },
        Err(_) => key.to_string(),
    }
}

fn format_durability(durability: &stellar_xdr::curr::ContractDataDurability) -> &'static str {
    match durability {
        stellar_xdr::curr::ContractDataDurability::Temporary => "temporary",
        stellar_xdr::curr::ContractDataDurability::Persistent => "persistent",
    }
}

fn describe_value(hex_xdr: &str, show_xdr: bool) -> String {
    if show_xdr {
        return hex_xdr.to_string();
    }

    let Some(bytes) = hex::decode(hex_xdr).ok() else {
        return hex_xdr.to_string();
    };
    let Ok(entry) = LedgerEntry::from_xdr(&bytes, Limits::none()) else {
        return hex_xdr.to_string();
    };

    match entry.data {
        LedgerEntryData::ContractData(data) => format!(
            "{} ({}): {}",
            scval_to_readable_string(&ScVal::Address(data.contract)),
            format_durability(&data.durability),
            scval_to_readable_string(&data.val)
        ),
        LedgerEntryData::ContractCode(code) => format!("contract_code {}", hex::encode(code.hash.0)),
        LedgerEntryData::Account(account) => format!(
            "account balance={} seq={}",
            account.balance, account.seq_num.0
        ),
        LedgerEntryData::Ttl(ttl) => format!("ttl live_until={}", ttl.live_until_ledger_seq),
        other => format!("{other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diff(change_type: DiffChangeType) -> StateDiff {
        StateDiff {
            entries: vec![LedgerEntryDiff {
                key: "not-base64-key".to_string(),
                before: Some("deadbeef".to_string()),
                after: Some("cafebabe".to_string()),
                change_type,
            }],
        }
    }

    #[test]
    fn human_diff_lists_changed_entries_and_counts() {
        let rendered = render_state_diff_human(&diff(DiffChangeType::Updated), true);
        assert!(rendered.contains("Created: 0  Updated: 1  Deleted: 0"));
        assert!(rendered.contains("~ UPDATED"));
        assert!(rendered.contains("before: deadbeef"));
        assert!(rendered.contains("after:  cafebabe"));
    }

    #[test]
    fn json_diff_serializes_entries() {
        let rendered = render_state_diff(&diff(DiffChangeType::Created), DiffOutput::Json, false);
        let parsed: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(parsed["entries"][0]["key"], "not-base64-key");
        assert_eq!(parsed["entries"][0]["change_type"], "Created");
    }

    #[test]
    fn unchanged_entries_are_omitted_from_human_details() {
        let rendered = render_state_diff_human(&diff(DiffChangeType::Unchanged), false);
        assert!(rendered.contains("No ledger state changes."));
    }
}
