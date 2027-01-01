pub mod trace_tree;

use anyhow::{Context, Result};
use grat_core::types::report::DiagnosticReport;

pub fn print_diagnostic_reports(reports: &[DiagnosticReport], output_format: &str) -> Result<()> {
    match output_format {
        "json" => {
            let rendered = if reports.len() == 1 {
                serde_json::to_string_pretty(&reports[0])
            } else {
                serde_json::to_string_pretty(reports)
            }
            .context("Failed to serialize diagnostic reports to JSON")?;
            println!("{rendered}");
        }
        "short" | "compact" => {
            for report in reports {
                println!(
                    "[{}] {}: {}",
                    report.error_category, report.error_name, report.summary
                );
            }
        }
        _ => {
            for report in reports {
                print_human_report(report);
            }
        }
    }
    Ok(())
}

fn print_human_report(report: &DiagnosticReport) {
    println!(
        "[{}] {}: {}",
        report.error_category, report.error_name, report.summary
    );
    if !report.detailed_explanation.trim().is_empty() {
        println!("{}", report.detailed_explanation.trim());
    }

    if !report.root_causes.is_empty() {
        println!();
        println!("COMMON CAUSES");
        for cause in &report.root_causes {
            println!("  - {} ({})", cause.description, cause.likelihood);
        }
    }

    if !report.suggested_fixes.is_empty() {
        println!();
        println!("SUGGESTED FIXES");
        for fix in &report.suggested_fixes {
            println!("  - {} ({})", fix.description, fix.difficulty);
        }
    }

    println!();
    println!("FEE BREAKDOWN");
    if let Some(context) = &report.transaction_context {
        println!("  Total charged fee: {}", context.fee.total_charged_fee);
        println!("  Inclusion fee:     {}", context.fee.inclusion_fee);
        println!("  Resource fee:      {}", context.fee.resource_fee);
        let resources = &context.resources;
        if resources.cpu_instructions_used == 0
            && resources.memory_bytes_used == 0
            && resources.read_bytes == 0
            && resources.write_bytes == 0
        {
            println!("No resource usage data is available for this transaction.");
        } else {
            println!(
                "  CPU instructions:  {} / {}",
                resources.cpu_instructions_used, resources.cpu_instructions_limit
            );
            println!(
                "  Memory bytes:      {} / {}",
                resources.memory_bytes_used, resources.memory_bytes_limit
            );
            println!("  Read bytes:        {}", resources.read_bytes);
            println!("  Write bytes:       {}", resources.write_bytes);
        }
    } else {
        println!("  (no transaction fee context available)");
        println!("No resource usage data is available for this transaction.");
    }
}
