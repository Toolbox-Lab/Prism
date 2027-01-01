//! `grat history` - list locally cached (decoded) transaction artifacts.

use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(clap::Args, Debug)]
pub struct HistoryArgs {
    /// Maximum number of entries to show
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
    /// Print machine-readable JSON
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct HistoryEntry {
    /// Path relative to the cache directory.
    pub path: String,
    pub size_bytes: u64,
    pub modified_unix: Option<u64>,
}

/// Cache directory shared with [`grat_core::cache::store::CacheStore`].
pub fn cache_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("dev", "grat", "grat").map(|dirs| dirs.cache_dir().to_path_buf())
}

/// Walk `dir` and return its files, most recently modified first.
pub fn collect_history(dir: &Path, limit: usize) -> std::io::Result<Vec<HistoryEntry>> {
    let mut entries = Vec::new();
    if dir.exists() {
        let mut pending = vec![dir.to_path_buf()];
        while let Some(current) = pending.pop() {
            for item in std::fs::read_dir(&current)? {
                let item = item?;
                let path = item.path();
                let metadata = item.metadata()?;
                if metadata.is_dir() {
                    pending.push(path);
                } else if metadata.is_file() {
                    entries.push(HistoryEntry {
                        path: path
                            .strip_prefix(dir)
                            .unwrap_or(&path)
                            .to_string_lossy()
                            .into_owned(),
                        size_bytes: metadata.len(),
                        modified_unix: metadata
                            .modified()
                            .ok()
                            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|elapsed| elapsed.as_secs()),
                    });
                }
            }
        }
    }
    entries.sort_by(|a, b| {
        b.modified_unix
            .cmp(&a.modified_unix)
            .then(a.path.cmp(&b.path))
    });
    entries.truncate(limit);
    Ok(entries)
}

pub fn run(args: &HistoryArgs) -> anyhow::Result<()> {
    let Some(dir) = cache_dir() else {
        anyhow::bail!("could not determine the cache directory");
    };
    let entries = collect_history(&dir, args.limit)?;

    if args.json {
        println!("{}", serde_json::to_string_pretty(&entries)?);
        return Ok(());
    }

    if entries.is_empty() {
        println!("No cached artifacts in {} yet.", dir.display());
        return Ok(());
    }

    println!("Cached artifacts in {}:", dir.display());
    for entry in &entries {
        let modified = entry
            .modified_unix
            .map_or_else(|| "-".to_string(), |secs| format!("{secs}"));
        println!(
            "  {:>10} bytes  modified {:<12}  {}",
            entry.size_bytes, modified, entry.path
        );
    }
    println!("(`modified` is seconds since the Unix epoch.)");

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_nested_files_most_recent_first() {
        let dir = std::env::temp_dir().join(format!("grat-history-test-{}", std::process::id()));
        let nested = dir.join("wasm");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(dir.join("old.bin"), b"old").unwrap();
        std::fs::write(nested.join("new.bin"), b"newer").unwrap();

        let entries = collect_history(&dir, 10).unwrap();

        assert_eq!(entries.len(), 2);
        assert!(entries
            .iter()
            .any(|entry| entry.path == "wasm\\new.bin" || entry.path == "wasm/new.bin"));
        assert!(entries
            .iter()
            .all(|entry| entry.size_bytes > 0 && entry.modified_unix.is_some()));

        let limited = collect_history(&dir, 1).unwrap();
        assert_eq!(limited.len(), 1);

        let _ = std::fs::remove_dir_all(dir);
    }
}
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
