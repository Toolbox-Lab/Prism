use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use fs2::FileExt;
use serde::{Deserialize, Serialize};

const HISTORY_DIR: &str = ".grat";
const HISTORY_FILE: &str = "history.json";
const MAX_ENTRIES: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HistoryEntry {
    tx_hash: String,
    timestamp: u64,
}

pub async fn run(output_format: &str) -> anyhow::Result<()> {
    let entries = load_history()?;
    if matches!(
        crate::output::OutputFormat::parse(output_format),
        crate::output::OutputFormat::Json
    ) {
        println!("{}", serde_json::to_string_pretty(&entries)?);
        return Ok(());
    }
    if entries.is_empty() {
        println!("No transaction history found.");
        return Ok(());
    }

    println!("{:<4} {:<66} {}", "#", "Transaction Hash", "Decoded");
    println!("{}", "-".repeat(100));
    for (i, entry) in entries.iter().enumerate() {
        println!(
            "{:<4} {:<66} {}",
            i + 1,
            entry.tx_hash,
            relative_time(entry.timestamp)
        );
    }
    Ok(())
}

pub fn append_to_history(tx_hash: &str) -> anyhow::Result<()> {
    let path = history_path()?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let lock_path = path.with_extension("json.lock");
    let lock_file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)?;
    lock_file.lock_exclusive()?;

    let result = (|| {
        let mut entries = load_history()?;
        // Remove any existing entry with the same hash to keep unique.
        entries.retain(|e| e.tx_hash != tx_hash);
        entries.insert(
            0,
            HistoryEntry {
                tx_hash: tx_hash.to_string(),
                timestamp: now_unix(),
            },
        );
        entries.truncate(MAX_ENTRIES);
        save_history(&entries)
    })();

    let _ = fs2::FileExt::unlock(&lock_file);
    result
}

fn history_path() -> anyhow::Result<PathBuf> {
    let home =
        dirs::home_dir().ok_or_else(|| anyhow::anyhow!("Could not determine home directory"))?;
    Ok(home.join(HISTORY_DIR).join(HISTORY_FILE))
}

fn load_history() -> anyhow::Result<Vec<HistoryEntry>> {
    let path = history_path()?;
    if !path.exists() {
        return Ok(Vec::new());
    }
    let contents = fs::read_to_string(&path)?;
    let entries = serde_json::from_str(&contents)?;
    Ok(entries)
}

fn save_history(entries: &[HistoryEntry]) -> anyhow::Result<()> {
    let path = history_path()?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(entries)?;
    fs::write(path, json)?;
    Ok(())
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn relative_time(timestamp: u64) -> String {
    let now = now_unix();
    let diff = now.saturating_sub(timestamp);
    if diff < 60 {
        elapsed_time(diff, "second")
    } else if diff < 3600 {
        elapsed_time(diff / 60, "minute")
    } else if diff < 86400 {
        elapsed_time(diff / 3600, "hour")
    } else {
        elapsed_time(diff / 86400, "day")
    }
}

fn elapsed_time(amount: u64, unit: &str) -> String {
    let suffix = if amount == 1 { "" } else { "s" };
    format!("{amount} {unit}{suffix} ago")
}
