//! `grat db <path|status|update>` - manage the local error-taxonomy database.

use grat_core::taxonomy::{loader::TaxonomyDatabase, updater};

#[derive(clap::Subcommand, Debug)]
pub enum DbCommands {
    /// Print the path of the local taxonomy database
    Path,
    /// Show whether the database exists and how many entries it has
    Status,
    /// Download the latest taxonomy database
    Update {
        /// Report the current state without touching the network
        #[arg(long)]
        offline: bool,
    },
}

#[derive(clap::Args, Debug)]
pub struct DbArgs {
    #[command(subcommand)]
    pub command: DbCommands,
}

pub async fn run(args: &DbArgs) -> anyhow::Result<()> {
    match &args.command {
        DbCommands::Path => match updater::db_file_path() {
            Some(path) => println!("{}", path.display()),
            None => anyhow::bail!("could not determine the taxonomy database path"),
        },
        DbCommands::Status => {
            let embedded = TaxonomyDatabase::load_embedded()?;
            println!("embedded entries: {}", embedded.len());

            match updater::db_file_path() {
                Some(path) if path.exists() => {
                    let metadata = std::fs::metadata(&path)?;
                    println!("database: {} ({} bytes)", path.display(), metadata.len());
                    match TaxonomyDatabase::load_latest() {
                        Ok(database) => println!("loaded entries: {}", database.len()),
                        Err(error) => println!("database is unreadable: {error}"),
                    }
                }
                Some(path) => println!(
                    "database: {} (not downloaded yet; run `grat db update`)",
                    path.display()
                ),
                None => anyhow::bail!("could not determine the taxonomy database path"),
            }
        }
        DbCommands::Update { offline } => {
            if *offline {
                println!("offline: not contacting the network");
                return Ok(());
            }

            // Drop the 24h update cache so an explicit `db update` always
            // re-downloads instead of being skipped as "checked recently".
            if let Some(cache) = updater::cache_file_path() {
                let _ = std::fs::remove_file(cache);
            }

            updater::check_and_update(false).await?;

            match updater::db_file_path() {
                Some(path) if path.exists() => {
                    println!("taxonomy database updated: {}", path.display());
                }
                _ => println!(
                    "taxonomy update did not complete; the embedded database is still used"
                ),
            }
        }
    }

    Ok(())
}
