//! `grat diagnostic` - environment and RPC connectivity self-checks.

use std::time::Duration;

use colored::Colorize;
use grat_core::taxonomy::{loader::TaxonomyDatabase, updater};
use serde::Serialize;

#[derive(clap::Args, Debug)]
pub struct DiagnosticArgs {
    /// RPC endpoint to probe
    #[arg(long, default_value = "https://soroban-testnet.stellar.org")]
    pub rpc_url: String,
    /// Print machine-readable JSON
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Serialize)]
pub struct CheckReport {
    pub name: String,
    pub status: CheckStatus,
    pub detail: String,
}

fn report(name: &str, status: CheckStatus, detail: String) -> CheckReport {
    CheckReport {
        name: name.to_string(),
        status,
        detail,
    }
}

pub fn platform_check() -> CheckReport {
    report(
        "platform",
        CheckStatus::Pass,
        format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
    )
}

pub fn storage_check() -> CheckReport {
    let Some(dirs) = directories::ProjectDirs::from("dev", "grat", "grat") else {
        return report(
            "storage",
            CheckStatus::Fail,
            "could not determine the grat directories".to_string(),
        );
    };

    let mut writable = Vec::new();
    for dir in [dirs.cache_dir(), dirs.config_dir(), dirs.data_dir()] {
        if let Err(error) = std::fs::create_dir_all(dir) {
            return report(
                "storage",
                CheckStatus::Fail,
                format!("cannot create {}: {error}", dir.display()),
            );
        }
        writable.push(dir.display().to_string());
    }

    report("storage", CheckStatus::Pass, writable.join(", "))
}

pub fn taxonomy_check() -> CheckReport {
    match TaxonomyDatabase::load_embedded() {
        Ok(database) => {
            let disk = updater::db_file_path()
                .filter(|path| path.exists())
                .map_or_else(
                    || "embedded database only".to_string(),
                    |path| format!("downloaded database at {}", path.display()),
                );
            report(
                "taxonomy",
                CheckStatus::Pass,
                format!("{} embedded entries; {disk}", database.len()),
            )
        }
        Err(error) => report("taxonomy", CheckStatus::Fail, error.to_string()),
    }
}

pub async fn rpc_check(client: &reqwest::Client, rpc_url: &str) -> CheckReport {
    let url = format!("{}/health", rpc_url.trim_end_matches('/'));
    match client.get(&url).send().await {
        Ok(response) if response.status().is_success() => report("rpc", CheckStatus::Pass, url),
        Ok(response) => report(
            "rpc",
            CheckStatus::Warn,
            format!("{url} answered HTTP {}", response.status()),
        ),
        Err(error) => report("rpc", CheckStatus::Fail, format!("{url}: {error}")),
    }
}

pub async fn run(args: &DiagnosticArgs) -> anyhow::Result<()> {
    let client = reqwest::Client::builder()
        .user_agent("grat-diagnostic")
        .timeout(Duration::from_secs(10))
        .build()?;

    let reports = vec![
        platform_check(),
        storage_check(),
        taxonomy_check(),
        rpc_check(&client, &args.rpc_url).await,
    ];

    if args.json {
        println!("{}", serde_json::to_string_pretty(&reports)?);
    } else {
        for check in &reports {
            let label = match check.status {
                CheckStatus::Pass => "PASS".green(),
                CheckStatus::Warn => "WARN".yellow(),
                CheckStatus::Fail => "FAIL".red(),
            };
            println!("{label}  {}: {}", check.name, check.detail);
        }
    }

    if reports
        .iter()
        .any(|check| check.status == CheckStatus::Fail)
    {
        anyhow::bail!("one or more diagnostic checks failed");
    }

    Ok(())
}
