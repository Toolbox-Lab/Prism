use std::collections::HashSet;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use clap::Args;
use futures_util::StreamExt;
use grat_core::types::config::NetworkConfig;
use grat_core::types::report::DiagnosticReport;
use indicatif::ProgressBar;

use crate::commands::decode::{decode_input, DecodedInput};
use crate::ui::error_summary::ErrorSummaryList;

const DEFAULT_BATCH_CONCURRENCY: usize = 8;

#[derive(Debug, Args)]
pub struct BatchArgs {
    /// Transaction hashes, raw base64 XDR blobs, or a path to a file with one
    /// input per line (`-` reads stdin)
    #[arg(value_name = "TX_HASH|XDR|FILE")]
    pub tx_hashes: Vec<String>,

    /// Read transaction hashes or raw XDR from a file, one per line (`-` reads stdin)
    #[arg(long, short = 'f', value_name = "PATH")]
    pub file: Option<String>,
}

struct BatchResult {
    input: String,
    label: String,
    reports: Vec<DiagnosticReport>,
}

pub async fn run(args: BatchArgs, network: &NetworkConfig) -> anyhow::Result<()> {
    run_with_options(args, network, "human", None, false).await
}

/// Decode a batch of transaction hashes or raw XDR inputs with explicit
/// output, save, and offline options.
pub async fn run_with_options(
    args: BatchArgs,
    network: &NetworkConfig,
    output_format: &str,
    save: Option<&str>,
    offline: bool,
) -> anyhow::Result<()> {
    let entries = collect_entries(&args)?;
    let total = entries.len();

    let spinner = ProgressBar::new_spinner();
    spinner.set_message(format!("Decoding {total} transactions..."));
    spinner.enable_steady_tick(Duration::from_millis(100));

    let decodes = entries.into_iter().enumerate().map(|(index, entry)| {
        let network = network.clone();
        async move {
            let result = decode_input(&entry, &network, offline, false).await;
            (index, entry, result)
        }
    });
    let mut stream =
        futures_util::stream::iter(decodes).buffer_unordered(DEFAULT_BATCH_CONCURRENCY);

    let mut results = Vec::new();
    let mut failures = Vec::new();
    let mut completed = 0usize;

    while let Some((index, entry, result)) = stream.next().await {
        completed += 1;
        spinner.set_message(format!("Decoding transactions... ({completed}/{total})"));

        match result {
            Ok(decoded) => {
                let label = batch_label(&entry, &decoded);
                results.push((
                    index,
                    BatchResult {
                        input: entry,
                        label,
                        reports: decoded.reports,
                    },
                ));
            }
            Err(error) => failures.push((index, entry, error.to_string())),
        }
    }

    spinner.finish_and_clear();

    results.sort_by_key(|(index, _)| *index);
    let results: Vec<BatchResult> = results.into_iter().map(|(_, result)| result).collect();
    failures.sort_by_key(|(index, _, _)| *index);
    let failures: Vec<(String, String)> = failures
        .into_iter()
        .map(|(_, input, error)| (input, error))
        .collect();

    for (input, error) in &failures {
        eprintln!(
            "Failed to decode transaction {}: {error}",
            failure_label(input)
        );
    }

    let json_output = if output_format == "json" || save.is_some() {
        Some(render_batch_json(&results, &failures)?)
    } else {
        None
    };

    match output_format {
        "json" => {
            if let Some(json) = &json_output {
                println!("{json}");
            }
        }
        "compact" | "short" => {
            for line in format_short_results(&results) {
                println!("{line}");
            }
        }
        _ => {
            let summary: Vec<(String, Vec<DiagnosticReport>)> = results
                .iter()
                .map(|result| (result.label.clone(), result.reports.clone()))
                .collect();
            ErrorSummaryList::render(&summary);
        }
    }

    if let Some(path) = save {
        if let Some(json) = &json_output {
            save_batch_output(path, json)?;
            eprintln!("Saved report to {path}");
        }
    }

    if !failures.is_empty() {
        anyhow::bail!(
            "{} of {total} batch entries failed to decode",
            failures.len()
        );
    }

    Ok(())
}

fn collect_entries(args: &BatchArgs) -> anyhow::Result<Vec<String>> {
    let mut entries = Vec::new();

    if let Some(file) = &args.file {
        append_entries_from_file(Path::new(file), &mut entries)?;
    }

    for value in &args.tx_hashes {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "-" || Path::new(trimmed).is_file() {
            append_entries_from_file(Path::new(trimmed), &mut entries)?;
        } else {
            entries.push(trimmed.to_string());
        }
    }

    // Keep the first occurrence of each input so repeated CI log lines do not
    // trigger duplicate RPC work or duplicate rows.
    let mut seen = HashSet::new();
    entries.retain(|entry| seen.insert(entry.clone()));

    if entries.is_empty() {
        anyhow::bail!(
            "No transaction hashes or raw XDR were provided; pass hashes, XDR, or an input file"
        );
    }

    Ok(entries)
}

fn append_entries_from_file(path: &Path, entries: &mut Vec<String>) -> anyhow::Result<()> {
    let content = if path == Path::new("-") {
        let mut content = String::new();
        std::io::stdin()
            .read_to_string(&mut content)
            .map_err(|error| anyhow::anyhow!("Failed to read batch input from stdin: {error}"))?;
        content
    } else {
        std::fs::read_to_string(path).map_err(|error| {
            anyhow::anyhow!(
                "Failed to read batch input file '{}': {error}",
                path.display()
            )
        })?
    };
    entries.extend(parse_entry_lines(&content));
    Ok(())
}

fn parse_entry_lines(content: &str) -> Vec<String> {
    content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(ToOwned::to_owned)
        .collect()
}

fn batch_label(input: &str, decoded: &DecodedInput) -> String {
    if !decoded.is_raw {
        return input.trim().to_string();
    }
    decoded
        .reports
        .iter()
        .find_map(|report| {
            report
                .transaction_context
                .as_ref()
                .map(|context| context.tx_hash.clone())
        })
        .filter(|hash| !hash.is_empty())
        .unwrap_or_else(|| "raw-xdr".to_string())
}

fn failure_label(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.chars().count() <= 64 {
        return trimmed.to_string();
    }
    let prefix: String = trimmed.chars().take(24).collect();
    format!("{prefix}...")
}

fn format_short_results(results: &[BatchResult]) -> Vec<String> {
    let mut lines = Vec::new();
    for result in results {
        for report in &result.reports {
            lines.push(format!(
                "{}: [{}] {}: {}",
                result.label, report.error_category, report.error_name, report.summary
            ));
        }
    }
    lines
}

fn render_batch_json(
    results: &[BatchResult],
    failures: &[(String, String)],
) -> anyhow::Result<String> {
    let output = serde_json::json!({
        "total": results.len() + failures.len(),
        "succeeded": results.len(),
        "failed": failures.len(),
        "results": results
            .iter()
            .map(|result| {
                serde_json::json!({
                    "input": result.input,
                    "tx_hash": result.label,
                    "reports": result.reports,
                })
            })
            .collect::<Vec<_>>(),
        "errors": failures
            .iter()
            .map(|(input, error)| {
                serde_json::json!({
                    "input": input,
                    "error": error,
                })
            })
            .collect::<Vec<_>>(),
    });
    Ok(serde_json::to_string_pretty(&output)?)
}

fn save_batch_output(path: &str, json: &str) -> anyhow::Result<()> {
    if let Some(parent) = Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|error| {
                anyhow::anyhow!("Failed to create folder '{}': {error}", parent.display())
            })?;
        }
    }
    std::fs::write(path, json)
        .map_err(|error| anyhow::anyhow!("Failed to write save file '{path}': {error}"))
}

#[cfg(test)]
mod tests {
    use super::{
        failure_label, format_short_results, parse_entry_lines, render_batch_json, BatchResult,
    };
    use grat_core::types::report::DiagnosticReport;

    fn sample_result(label: &str, error_name: &str) -> BatchResult {
        BatchResult {
            input: label.to_string(),
            label: label.to_string(),
            reports: vec![DiagnosticReport::new("Soroban", 0, error_name, "summary")],
        }
    }

    #[test]
    fn parses_file_lines_and_skips_comments_and_blanks() {
        let entries = parse_entry_lines("  abc  \n\n# comment\nraw-xdr\n");

        assert_eq!(entries, vec!["abc".to_string(), "raw-xdr".to_string()]);
    }

    #[test]
    fn short_format_includes_label_category_and_name() {
        let lines = format_short_results(&[sample_result("tx1", "Trapped")]);

        assert_eq!(lines, vec!["tx1: [Soroban] Trapped: summary".to_string()]);
    }

    #[test]
    fn json_format_aggregates_results_and_errors() {
        let results = vec![sample_result("tx1", "Trapped")];
        let failures = vec![("bad".to_string(), "boom".to_string())];

        let json: serde_json::Value =
            serde_json::from_str(&render_batch_json(&results, &failures).unwrap()).unwrap();

        assert_eq!(json["total"], 2);
        assert_eq!(json["succeeded"], 1);
        assert_eq!(json["failed"], 1);
        assert_eq!(json["results"][0]["tx_hash"], "tx1");
        assert_eq!(json["results"][0]["reports"][0]["error_name"], "Trapped");
        assert_eq!(json["errors"][0]["input"], "bad");
        assert_eq!(json["errors"][0]["error"], "boom");
    }

    #[test]
    fn failure_label_truncates_long_raw_inputs() {
        assert_eq!(failure_label("short"), "short");
        let long = "A".repeat(100);
        assert_eq!(failure_label(&long).chars().count(), 27);
        assert!(failure_label(&long).ends_with("..."));
    }
}
