//! `grat search-error <query>` - search the local error taxonomy by code,
//! name or keyword.

use colored::Colorize;
use grat_core::taxonomy::{
    loader::TaxonomyDatabase,
    schema::{ErrorCategory, TaxonomyEntry},
};

#[derive(clap::Args, Debug)]
pub struct SearchErrorArgs {
    /// Error code (e.g. 12), name or keyword to search for
    pub query: String,
    /// Restrict results to one category (budget, storage, auth, context,
    /// value, object, crypto, contract, wasm, events)
    #[arg(long)]
    pub category: Option<String>,
    /// Maximum number of entries to print
    #[arg(long, default_value_t = 10)]
    pub limit: usize,
    /// Print machine-readable JSON
    #[arg(long)]
    pub json: bool,
}

/// Parse a category name case-insensitively (`auth`, `Auth`, ...).
pub fn parse_category(value: &str) -> Option<ErrorCategory> {
    ErrorCategory::ALL
        .into_iter()
        .find(|category| format!("{category:?}").eq_ignore_ascii_case(value))
}

/// Search the taxonomy: a numeric query matches codes exactly, anything else
/// goes through the ranked full-text search. Results honour the category
/// filter and the limit.
pub fn search_entries<'db>(
    database: &'db TaxonomyDatabase,
    query: &str,
    category: Option<&ErrorCategory>,
    limit: usize,
) -> Vec<&'db TaxonomyEntry> {
    let mut results: Vec<&TaxonomyEntry> = match query.trim().parse::<u32>() {
        Ok(code) => database
            .all_entries()
            .iter()
            .filter(|entry| entry.code == code)
            .collect(),
        Err(_) => database.search(query),
    };

    if let Some(category) = category {
        results.retain(|entry| &entry.category == category);
    }
    results.truncate(limit);
    results
}

pub fn run(args: &SearchErrorArgs) -> anyhow::Result<()> {
    let category = match &args.category {
        Some(value) => Some(parse_category(value).ok_or_else(|| {
            anyhow::anyhow!(
                "unknown category '{value}'; expected one of: budget, storage, auth, \
                 context, value, object, crypto, contract, wasm, events"
            )
        })?),
        None => None,
    };

    let database = TaxonomyDatabase::load_latest()?;
    let results = search_entries(&database, &args.query, category.as_ref(), args.limit);

    if args.json {
        println!("{}", serde_json::to_string_pretty(&results)?);
        return Ok(());
    }

    if results.is_empty() {
        println!(
            "No taxonomy entries matched '{}'. Try a broader keyword or `grat db update`.",
            args.query
        );
        return Ok(());
    }

    for entry in results {
        println!(
            "{} {} [{}] {}",
            format!("{}", entry.category).bold(),
            format!("#{}", entry.code).cyan(),
            entry.severity.yellow(),
            entry.name.bold(),
        );
        println!("    {}", entry.summary);
        println!("    id: {}", entry.id.dimmed());
    }

    Ok(())
}
