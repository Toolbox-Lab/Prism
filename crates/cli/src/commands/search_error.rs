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
use clap::Parser;
use grat_core::taxonomy::loader::TaxonomyDatabase;
use serde::Serialize;
use tabled::Table;
use tabled::Tabled;

#[derive(Parser, Debug)]
#[command(
    about = "Search the taxonomy database for specific error names, categories, or descriptions"
)]
pub struct SearchErrorArgs {
    #[arg(help = "The search query (case-insensitive substring match)")]
    pub query: String,
}

#[derive(Tabled, Serialize)]
struct SearchResultRow {
    #[tabled(rename = "Category")]
    category: String,
    #[tabled(rename = "Code")]
    code: u32,
    #[tabled(rename = "Name")]
    name: String,
    #[tabled(rename = "Summary")]
    summary: String,
    #[tabled(skip)]
    severity: String,
}

pub async fn run(args: SearchErrorArgs, output_format: &str) -> anyhow::Result<()> {
    let db = TaxonomyDatabase::load_latest()?;

    let results = db.search(&args.query);

    let rows: Vec<SearchResultRow> = results
        .into_iter()
        .map(|entry| SearchResultRow {
            category: entry.category.to_string(),
            code: entry.code,
            name: entry.name.clone(),
            summary: entry.summary.clone(),
            severity: entry.severity.clone(),
        })
        .collect();

    if matches!(
        crate::output::OutputFormat::parse(output_format),
        crate::output::OutputFormat::Json
    ) {
        println!("{}", serde_json::to_string_pretty(&rows)?);
        return Ok(());
    }

    if rows.is_empty() {
        println!("No matching entries found for '{}'", args.query);
        return Ok(());
    }

    let table = Table::new(rows);
    println!("{table}");

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_row() -> SearchResultRow {
        SearchResultRow {
            category: "Budget".to_string(),
            code: 1,
            name: "CPUExceeded".to_string(),
            summary: "CPU limit exceeded".to_string(),
            severity: "Error".to_string(),
        }
    }

    #[test]
    fn json_payload_exposes_expected_fields() {
        let value = serde_json::to_value(sample_row()).expect("row should serialize to JSON");
        let object = value
            .as_object()
            .expect("row should serialize as a JSON object");

        for field in ["category", "code", "name", "summary", "severity"] {
            assert!(
                object.contains_key(field),
                "JSON payload is missing '{field}' field"
            );
        }

        assert_eq!(
            object.len(),
            5,
            "JSON payload should only contain the documented fields"
        );
        assert_eq!(object["category"], serde_json::json!("Budget"));
        assert_eq!(object["code"], serde_json::json!(1));
        assert_eq!(object["name"], serde_json::json!("CPUExceeded"));
        assert_eq!(object["summary"], serde_json::json!("CPU limit exceeded"));
        assert_eq!(object["severity"], serde_json::json!("Error"));
    }

    #[test]
    fn json_payload_is_an_array_of_entries() {
        let payload = vec![sample_row(), sample_row()];
        let value = serde_json::to_value(&payload).expect("rows should serialize to JSON");

        assert!(value.is_array(), "JSON payload should be an array");
        assert_eq!(value.as_array().map(Vec::len), Some(2));
    }

    #[test]
    fn taxonomy_entries_expose_severity_for_json_output() {
        let db = TaxonomyDatabase::load_embedded().expect("embedded taxonomy should load");
        let results = db.search("budget");

        assert!(
            !results.is_empty(),
            "embedded taxonomy should contain budget entries"
        );

        for entry in results {
            assert!(
                !entry.severity.trim().is_empty(),
                "taxonomy entry {} has no severity",
                entry.name
            );
        }
    }
}
