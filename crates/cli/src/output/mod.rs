#![allow(dead_code)]

use grat_core::types::{
    report::DiagnosticReport,
    trace::{DiffChangeType, ExecutionTrace, ResourceProfile, StateDiff},
};

pub mod auth_tree;
pub mod compact;
pub mod human;
pub mod json;
pub mod renderers;
pub mod theme;
pub mod trace_tree;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Human,
    Json,
    Short,
}

impl OutputFormat {
    pub fn parse(value: &str) -> Self {
        match value {
            "json" => Self::Json,
            "compact" | "short" => Self::Short,
            _ => Self::Human,
        }
    }
}

pub type OutputMode = OutputFormat;

pub fn print_diagnostic_report(
    report: &DiagnosticReport,
    output_format: &str,
) -> anyhow::Result<()> {
    match OutputFormat::parse(output_format) {
        OutputFormat::Json => json::print_report(report),
        OutputFormat::Short => compact::print_report(report),
        OutputFormat::Human => human::print_report(report),
    }
}

pub fn print_diagnostic_reports(
    reports: &[DiagnosticReport],
    output_format: &str,
) -> anyhow::Result<()> {
    let format = OutputFormat::parse(output_format);

    if reports.is_empty() {
        return Ok(());
    }

    if format == OutputFormat::Json {
        if reports.len() == 1 {
            println!("{}", serde_json::to_string_pretty(&reports[0])?);
        } else {
            println!("{}", serde_json::to_string_pretty(reports)?);
        }
        return Ok(());
    }

    for (index, report) in reports.iter().enumerate() {
        if reports.len() > 1 {
            println!("\n=== Operation {} ===", index + 1);
        }
        match format {
            OutputFormat::Json => unreachable!(),
            OutputFormat::Short => compact::print_report(report)?,
            OutputFormat::Human => human::print_report(report)?,
        }
    }

    Ok(())
}

pub fn format_trace(trace: &ExecutionTrace, output_format: &str) -> anyhow::Result<String> {
    Ok(match OutputFormat::parse(output_format) {
        OutputFormat::Json => serde_json::to_string_pretty(trace)?,
        OutputFormat::Short => format_trace_summary(trace),
        OutputFormat::Human => {
            let mut out = trace_tree::render_trace_tree_string(trace)?;
            if !trace.diagnostic_events.is_empty() {
                out.push_str("\nDiagnostic Events:\n");
                for (idx, event) in trace.diagnostic_events.iter().enumerate() {
                    out.push_str(&format!("   [{}] {}\n", idx + 1, event.event_type));
                    for topic in &event.topics {
                        out.push_str(&format!("       topic: {}\n", topic));
                    }
                    for (key, value) in &event.data {
                        out.push_str(&format!("       {}: {}\n", key, value));
                    }
                }
            }
            if !trace.state_diff.entries.is_empty() {
                out.push_str(&format!(
                    "\nState Diff: {} entr{}\n",
                    trace.state_diff.entries.len(),
                    if trace.state_diff.entries.len() == 1 { "y" } else { "ies" }
                ));
            }
            out
        }
    })
}

pub fn print_resource_profile(
    profile: &ResourceProfile,
    output_format: &str,
) -> anyhow::Result<()> {
    match OutputFormat::parse(output_format) {
        OutputFormat::Json => println!("{}", serde_json::to_string_pretty(profile)?),
        OutputFormat::Short => println!("{}", format_resource_profile_summary(profile)),
        OutputFormat::Human => {
            println!("{}", renderers::render_section_header("Resource Profile"));
            println!(
                "{}",
                renderers::BudgetBar::new("CPU", profile.total_cpu, profile.cpu_limit).render()
            );
            println!(
                "{}",
                renderers::BudgetBar::new("Memory", profile.total_memory, profile.memory_limit)
                    .render()
            );
            println!(
                "{}",
                renderers::BudgetBar::new("Read", profile.total_read_bytes, profile.read_limit)
                    .render()
            );
            println!(
                "{}",
                renderers::BudgetBar::new("Write", profile.total_write_bytes, profile.write_limit)
                    .render()
            );
            let palette = theme::ColorPalette::default();
            for warning in &profile.warnings {
                println!("{} {warning}", palette.warning_text("⚠"));
            }
            println!();
            print!("{}", renderers::render_heatmap(profile));
        }
    }

    Ok(())
}
pub fn print_state_diff(diff: &StateDiff, output_format: &str) -> anyhow::Result<()> {
    match OutputFormat::parse(output_format) {
        OutputFormat::Json => println!("{}", serde_json::to_string_pretty(diff)?),
        OutputFormat::Short => println!("{}", format_state_diff_summary(diff)),
        OutputFormat::Human => {
            let _palette = theme::ColorPalette::default();
            println!("{}", renderers::render_section_header("State Differential"));
            println!("{}", renderers::render_state_diff_table(diff));
            println!();
            println!("Summary: {}", format_state_diff_summary(diff));
        }
    }

    Ok(())
}

pub fn print_whatif_status(
    tx_hash: &str,
    patch_file: Option<&str>,
    patch_count: Option<usize>,
    output_format: &str,
) -> anyhow::Result<()> {
    match OutputFormat::parse(output_format) {
        OutputFormat::Short => match (patch_file, patch_count) {
            (Some(path), Some(count)) => {
                println!("Status: Ready | Tx: {tx_hash} | Patches: {count} | Source: {path}");
            }
            _ => println!("Status: MissingModifyFile | Tx: {tx_hash}"),
        },
        OutputFormat::Json => {
            let payload = serde_json::json!({
                "tx_hash": tx_hash,
                "patch_file": patch_file,
                "patch_count": patch_count,
                "ready": patch_file.is_some(),
            });
            println!("{}", serde_json::to_string_pretty(&payload)?);
        }
        OutputFormat::Human => match patch_file {
            Some(path) => println!("Patches loaded from {path}"),
            None => {
                println!(
                    "No --modify file provided. Use a JSON patch file to specify modifications."
                );
            }
        },
    }

    Ok(())
}

fn format_trace_summary(trace: &ExecutionTrace) -> String {
    format!(
        "Status: Complete | Tx: {} | Invocations: {} | Changes: {} | CPU: {}/{} | Write: {}/{}",
        trace.tx_hash,
        trace.invocations.len(),
        trace.state_diff.entries.len(),
        trace.resource_profile.total_cpu,
        trace.resource_profile.cpu_limit,
        trace.resource_profile.total_write_bytes,
        trace.resource_profile.write_limit
    )
}

fn format_resource_profile_summary(profile: &ResourceProfile) -> String {
    let warning_suffix = if profile.warnings.is_empty() {
        String::new()
    } else {
        format!(" | Warnings: {}", profile.warnings.len())
    };

    format!(
        "Status: Complete | CPU: {}/{} | Memory: {}/{} | Read: {}/{} | Write: {}/{}{}",
        profile.total_cpu,
        profile.cpu_limit,
        profile.total_memory,
        profile.memory_limit,
        profile.total_read_bytes,
        profile.read_limit,
        profile.total_write_bytes,
        profile.write_limit,
        warning_suffix
    )
}

fn format_state_diff_summary(diff: &StateDiff) -> String {
    let mut created = 0usize;
    let mut updated = 0usize;
    let mut deleted = 0usize;

    for entry in &diff.entries {
        match entry.change_type {
            DiffChangeType::Created => created += 1,
            DiffChangeType::Updated => updated += 1,
            DiffChangeType::Deleted => deleted += 1,
            DiffChangeType::Unchanged => {}
        }
    }

    format!(
        "Status: Complete | Changes: {} | Created: {} | Updated: {} | Deleted: {}",
        diff.entries.len(),
        created,
        updated,
        deleted
    )
}

#[cfg(test)]
mod tests {
    use super::{format_trace, OutputFormat};
    use grat_core::types::trace::{
        ContractInvocation, ExecutionTrace, ResourceProfile, StateDiff, TraceId,
    };

    #[test]
    fn parses_short_and_compact_as_short_mode() {
        assert_eq!(OutputFormat::parse("short"), OutputFormat::Short);
        assert_eq!(OutputFormat::parse("compact"), OutputFormat::Short);
    }

    fn sample_trace() -> ExecutionTrace {
        ExecutionTrace {
            tx_hash: "abc123".to_string(),
            ledger_sequence: 42,
            network: "testnet".to_string(),
            invocations: vec![ContractInvocation {
                trace_id: TraceId::new(),
                contract_id: "CABC".to_string(),
                function_name: "transfer".to_string(),
                arguments: vec!["amount: 10".to_string()],
                return_value: None,
                host_calls: vec![],
                sub_invocations: vec![],
                total_cpu_instructions: 1_500,
                total_memory_bytes: 2_048,
                is_error: false,
            }],
            state_diff: StateDiff::default(),
            resource_profile: ResourceProfile::default(),
            diagnostic_events: vec![],
            auth_chains: vec![],
        }
    }

    #[test]
    fn format_trace_renders_tree_in_human_mode() {
        let out = format_trace(&sample_trace(), "human").expect("format trace");
        assert!(out.contains("Execution Trace Tree"));
        assert!(out.contains("CABC"));
        assert!(out.contains("transfer"));
    }

    #[test]
    fn format_trace_renders_summary_in_short_mode() {
        let out = format_trace(&sample_trace(), "short").expect("format trace");
        assert!(out.starts_with("Status: Complete"));
        assert!(out.contains("Tx: abc123"));
    }

    #[test]
    fn format_trace_renders_json_in_json_mode() {
        let out = format_trace(&sample_trace(), "json").expect("format trace");
        let value: serde_json::Value = serde_json::from_str(&out).expect("valid json");
        assert_eq!(value["tx_hash"], "abc123");
    }
}
