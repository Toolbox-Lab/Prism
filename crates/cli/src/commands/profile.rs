use anyhow::{Context, Result};
use clap::ValueEnum;
use grat_core::network::config::NetworkConfig;
use grat_core::types::trace::ResourceProfile;
use std::fmt::Write as _;
use std::path::Path;

const BAR_WIDTH: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum ProfileOutput {
    /// Human-readable bars, hotspots, and warnings.
    #[default]
    Human,
    /// Full ResourceProfile as JSON.
    Json,
    /// One-line summary for scripting.
    Compact,
}

#[derive(Debug, Clone, clap::Args)]
pub struct ProfileArgs {
    /// Transaction hash to profile.
    pub tx_hash: String,

    #[arg(long, value_enum)]
    pub output: Option<ProfileOutput>,

    /// Also write the JSON profile to this path.
    #[arg(long)]
    pub save: Option<std::path::PathBuf>,
}

pub async fn run(args: &ProfileArgs, config: &NetworkConfig) -> Result<()> {
    let trace = grat_core::replay::replay_transaction(&args.tx_hash, config)
        .await
        .with_context(|| {
            format!(
                "Failed to replay transaction {} for profiling",
                args.tx_hash
            )
        })?;
    let profile = &trace.resource_profile;

    if let Some(path) = &args.save {
        save_profile_json(profile, path)?;
    }

    println!(
        "{}",
        render_profile(profile, args.output.unwrap_or_default())
    );
    Ok(())
}

pub fn save_profile_json(profile: &ResourceProfile, path: &Path) -> Result<()> {
    let json = serde_json::to_string_pretty(profile)
        .context("Failed to serialize resource profile to JSON")?;
    std::fs::write(path, json)
        .with_context(|| format!("Failed to write resource profile to {}", path.display()))
}

pub fn render_profile(profile: &ResourceProfile, output: ProfileOutput) -> String {
    match output {
        ProfileOutput::Human => render_profile_human(profile),
        ProfileOutput::Json => render_profile_json(profile),
        ProfileOutput::Compact => render_profile_compact(profile),
    }
}

pub fn render_profile_json(profile: &ResourceProfile) -> String {
    serde_json::to_string_pretty(profile)
        .unwrap_or_else(|error| format!("{{\"error\":\"{error}\"}}"))
}

pub fn render_profile_human(profile: &ResourceProfile) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Resource Profile");
    let _ = writeln!(out, "================");
    let _ = writeln!(
        out,
        "{}",
        metric_line("CPU instructions", profile.total_cpu, profile.cpu_limit)
    );
    let _ = writeln!(
        out,
        "{}",
        metric_line("Memory", profile.total_memory, profile.memory_limit)
    );
    let _ = writeln!(
        out,
        "{}",
        metric_line(
            "Storage read bytes",
            profile.total_read_bytes,
            profile.read_limit
        )
    );
    let _ = writeln!(
        out,
        "{}",
        metric_line(
            "Storage write bytes",
            profile.total_write_bytes,
            profile.write_limit
        )
    );

    if !profile.warnings.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "Warnings:");
        for warning in &profile.warnings {
            let _ = writeln!(out, "  ! {warning}");
        }
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "Hotspots (top host calls by exclusive CPU):");
    if profile.hotspots.is_empty() {
        let _ = writeln!(out, "  (none captured)");
    }
    for (index, hotspot) in profile.hotspots.iter().enumerate() {
        let _ = writeln!(
            out,
            "  {}. {:<24} calls={} CPU={} ({:.1}%) Memory={} ({:.1}%)",
            index + 1,
            hotspot.location,
            hotspot.call_count,
            format_number(hotspot.cpu_instructions),
            hotspot.cpu_percentage,
            format_number(hotspot.memory_bytes),
            hotspot.memory_percentage
        );
    }

    out
}

pub fn render_profile_compact(profile: &ResourceProfile) -> String {
    format!(
        "profile cpu={} memory={} reads={} writes={} hotspots={} warnings={}",
        compact_metric(profile.total_cpu, profile.cpu_limit),
        compact_metric(profile.total_memory, profile.memory_limit),
        compact_metric(profile.total_read_bytes, profile.read_limit),
        compact_metric(profile.total_write_bytes, profile.write_limit),
        profile.hotspots.len(),
        profile.warnings.len()
    )
}

fn metric_line(label: &str, used: u64, limit: u64) -> String {
    let bar = usage_bar(used, limit);
    let value = if limit > 0 {
        format!(
            "{} / {} ({:.1}%)",
            format_number(used),
            format_number(limit),
            percentage(used, limit)
        )
    } else {
        format!("{} / n/a", format_number(used))
    };
    format!("{label:<20} {bar} {value}")
}

fn compact_metric(used: u64, limit: u64) -> String {
    if limit > 0 {
        format!(
            "{}/{} ({:.1}%)",
            format_number(used),
            format_number(limit),
            percentage(used, limit)
        )
    } else {
        format!("{}/n/a", format_number(used))
    }
}

fn usage_bar(used: u64, limit: u64) -> String {
    if limit == 0 {
        return format!("[{}]", "-".repeat(BAR_WIDTH));
    }

    let ratio = (used as f64 / limit as f64).clamp(0.0, 1.0);
    let filled = (ratio * BAR_WIDTH as f64).round() as usize;
    format!("[{}{}]", "#".repeat(filled), ".".repeat(BAR_WIDTH - filled))
}

fn percentage(used: u64, limit: u64) -> f64 {
    if limit == 0 {
        0.0
    } else {
        (used as f64 / limit as f64) * 100.0
    }
}

fn format_number(mut value: u64) -> String {
    if value == 0 {
        return "0".to_string();
    }

    let mut parts = Vec::new();
    while value > 0 {
        let remainder = value % 1000;
        value /= 1000;
        if value > 0 {
            parts.push(format!("{remainder:03}"));
        } else {
            parts.push(remainder.to_string());
        }
    }
    parts.reverse();
    parts.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use grat_core::types::trace::ResourceHotspot;

    fn sample_profile() -> ResourceProfile {
        ResourceProfile {
            total_cpu: 950,
            cpu_limit: 1000,
            total_memory: 50,
            memory_limit: 100,
            total_read_bytes: 4,
            total_write_bytes: 4,
            read_limit: 100,
            write_limit: 100,
            hotspots: vec![ResourceHotspot {
                location: "storage_get".to_string(),
                call_count: 2,
                cpu_instructions: 400,
                cpu_percentage: 42.1,
                memory_bytes: 20,
                memory_percentage: 40.0,
            }],
            warnings: vec!["CPU usage is at 95%".to_string()],
        }
    }

    #[test]
    fn human_output_renders_bars_hotspots_and_warnings() {
        let rendered = render_profile(&sample_profile(), ProfileOutput::Human);
        assert!(rendered.contains("CPU instructions"));
        assert!(rendered.contains("950 / 1,000 (95.0%)"));
        assert!(rendered.contains("storage_get"));
        assert!(rendered.contains("CPU usage is at 95%"));
    }

    #[test]
    fn json_output_contains_full_profile() {
        let rendered = render_profile(&sample_profile(), ProfileOutput::Json);
        let parsed: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(parsed["total_cpu"], 950);
        assert_eq!(parsed["hotspots"][0]["location"], "storage_get");
        assert_eq!(parsed["warnings"][0], "CPU usage is at 95%");
    }

    #[test]
    fn compact_output_is_a_single_line() {
        let rendered = render_profile(&sample_profile(), ProfileOutput::Compact);
        assert!(!rendered.contains('\n'));
        assert!(rendered.starts_with("profile cpu=950/1,000 (95.0%)"));
        assert!(rendered.contains("hotspots=1 warnings=1"));
    }

    #[test]
    fn missing_limits_render_as_not_available() {
        let profile = ResourceProfile::default();
        let human = render_profile(&profile, ProfileOutput::Human);
        assert!(human.contains("0 / n/a"));
        assert!(!human.contains("%"));
        let compact = render_profile(&profile, ProfileOutput::Compact);
        assert!(compact.contains("cpu=0/n/a"));
    }
}
