//! `grat clean` - prune local caches.

use std::io::Write;
use std::path::{Path, PathBuf};

use grat_core::taxonomy::updater;

#[derive(clap::Args, Debug)]
pub struct CleanArgs {
    /// Show what would be removed without deleting anything
    #[arg(long)]
    pub dry_run: bool,
    /// Skip the confirmation prompt
    #[arg(long)]
    pub force: bool,
    /// Also remove the downloaded taxonomy database
    #[arg(long)]
    pub taxonomy: bool,
}

/// Cache directory shared with the rest of the tool
/// (`<cache>/dev.grat.grat` style per-user directory).
pub fn cache_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("dev", "grat", "grat").map(|dirs| dirs.cache_dir().to_path_buf())
}

/// Total size of the files below `dir`, in bytes.
pub fn directory_size(dir: &Path) -> u64 {
    let mut total = 0;
    if let Ok(read_dir) = std::fs::read_dir(dir) {
        for item in read_dir.flatten() {
            let Ok(metadata) = item.metadata() else {
                continue;
            };
            if metadata.is_dir() {
                total += directory_size(&item.path());
            } else {
                total += metadata.len();
            }
        }
    }
    total
}

/// Number of files below `dir`.
pub fn count_files(dir: &Path) -> usize {
    let mut total = 0;
    if let Ok(read_dir) = std::fs::read_dir(dir) {
        for item in read_dir.flatten() {
            let Ok(metadata) = item.metadata() else {
                continue;
            };
            total += if metadata.is_dir() {
                count_files(&item.path())
            } else {
                1
            };
        }
    }
    total
}

/// Remove everything below `dir`, keeping `dir` itself.
pub fn clear_dir(dir: &Path) -> std::io::Result<()> {
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    std::fs::create_dir_all(dir)
}

fn confirm(prompt: &str) -> anyhow::Result<bool> {
    print!("{prompt} [y/N] ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    Ok(matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

pub fn run(args: &CleanArgs) -> anyhow::Result<()> {
    let cache_dir =
        cache_dir().ok_or_else(|| anyhow::anyhow!("could not determine the cache directory"))?;
    let taxonomy_path = args.taxonomy.then(updater::db_file_path).flatten();

    let files = count_files(&cache_dir)
        + taxonomy_path
            .as_deref()
            .filter(|path| path.exists())
            .map_or(0, |_| 1);
    let bytes = directory_size(&cache_dir)
        + taxonomy_path
            .as_deref()
            .filter(|path| path.exists())
            .map_or(0, |path| {
                std::fs::metadata(path).map_or(0, |meta| meta.len())
            });

    if files == 0 {
        println!("Nothing to clean.");
        return Ok(());
    }

    println!(
        "About to remove {files} file(s) ({:.1} KiB) from {}",
        bytes as f64 / 1024.0,
        cache_dir.display()
    );
    if let Some(path) = &taxonomy_path {
        println!("  and the taxonomy database at {}", path.display());
    }

    if args.dry_run {
        println!("dry run: nothing removed");
        return Ok(());
    }

    if !args.force && !confirm("Continue?")? {
        println!("aborted");
        return Ok(());
    }

    clear_dir(&cache_dir)?;
    if let Some(path) = taxonomy_path {
        match std::fs::remove_file(&path) {
            Ok(()) => println!("removed {}", path.display()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }

    println!("cache cleaned");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_and_clears_a_cache_directory() {
        let dir = std::env::temp_dir().join(format!("grat-clean-test-{}", std::process::id()));
        let nested = dir.join("taxonomy");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(dir.join("a.bin"), b"1234").unwrap();
        std::fs::write(nested.join("b.bin"), b"56").unwrap();

        assert_eq!(directory_size(&dir), 6);
        assert_eq!(count_files(&dir), 2);

        clear_dir(&dir).unwrap();
        assert_eq!(directory_size(&dir), 0);
        assert!(dir.exists());

        let _ = std::fs::remove_dir_all(dir);
    }
}
