use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

const HISTORY_DIR: &str = ".grat";
const HISTORY_FILE: &str = "history.json";
const MAX_ENTRIES: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HistoryEntry {
    tx_hash: String,
    timestamp: u64,
}

/// Record a decoded transaction hash in `~/.grat/history.json`.
pub fn append_to_history(tx_hash: &str) -> anyhow::Result<()> {
    let mut entries = load_history()?;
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
}

fn history_path() -> anyhow::Result<PathBuf> {
    let home = directories::BaseDirs::new()
        .map(|dirs| dirs.home_dir().to_path_buf())
        .ok_or_else(|| anyhow::anyhow!("Could not determine home directory"))?;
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
