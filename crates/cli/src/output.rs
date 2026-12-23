use grat_core::types::report::{DiagnosticReport, ResourceSummary};

const NO_RESOURCE_DATA: &str = "No resource usage data is available for this transaction.";

fn has_resource_data(resources: &ResourceSummary) -> bool {
    resources.cpu_instructions_used > 0
        || resources.cpu_instructions_limit > 0
        || resources.memory_bytes_used > 0
        || resources.memory_bytes_limit > 0
        || resources.read_bytes > 0
        || resources.read_bytes_limit > 0
        || resources.write_bytes > 0
}

pub fn print_diagnostic_reports(
    reports: &[DiagnosticReport],
    output_format: &str,
) -> anyhow::Result<()> {
    match output_format {
        "json" => {
            if let [report] = reports {
                println!("{}", serde_json::to_string_pretty(report)?);
            } else {
                println!("{}", serde_json::to_string_pretty(reports)?);
            }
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
            for (index, report) in reports.iter().enumerate() {
                if reports.len() > 1 {
                    println!("\n=== Operation {} ===", index + 1);
                }
                print_human_report(report);
            }
        }
    }
    Ok(())
}

fn print_human_report(report: &DiagnosticReport) {
    println!(
        "[{}] {} ({})",
        report.error_category, report.error_name, report.error_code
    );
    println!("Summary: {}", report.summary);

    if !report.detailed_explanation.trim().is_empty() {
        println!();
        println!("Detailed Explanation");
        println!("{}", report.detailed_explanation);
    }

    if let Some(context) = &report.transaction_context {
        println!();
        println!("Resource Usage");
        if has_resource_data(&context.resources) {
            println!(
                "CPU: {}/{}",
                context.resources.cpu_instructions_used, context.resources.cpu_instructions_limit
            );
            println!(
                "Memory: {}/{}",
                context.resources.memory_bytes_used, context.resources.memory_bytes_limit
            );
            println!(
                "Read: {}/{}",
                context.resources.read_bytes, context.resources.read_bytes_limit
            );
        } else {
            println!("{NO_RESOURCE_DATA}");
        }
        println!();
        println!("FEE BREAKDOWN");
        println!("Total charged fee: {}", context.fee.total_charged_fee);
        println!("Inclusion fee: {}", context.fee.inclusion_fee);
        println!("Resource fee: {}", context.fee.resource_fee);
        if let Some(bid_fee) = context.fee.bid_fee {
            println!("Bid fee: {bid_fee}");
        }
    }

    if !report.root_causes.is_empty() {
        println!();
        println!("COMMON CAUSES");
        for cause in &report.root_causes {
            println!("- [{}] {}", cause.likelihood, cause.description);
        }
    }

    if !report.suggested_fixes.is_empty() {
        println!();
        println!("SUGGESTED FIXES");
        for fix in &report.suggested_fixes {
            println!("- [{}] {}", fix.difficulty, fix.description);
        }
    }
}
