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
