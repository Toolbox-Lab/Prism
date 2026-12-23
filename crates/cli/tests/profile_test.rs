use grat_cli::commands::profile::{
    render_profile, save_profile_json, ProfileOutput,
};
use grat_core::types::trace::{ResourceHotspot, ResourceProfile};

fn sample_profile() -> ResourceProfile {
    ResourceProfile {
        total_cpu: 950,
        cpu_limit: 1000,
        total_memory: 50,
        memory_limit: 100,
        total_read_bytes: 4,
        total_write_bytes: 8,
        read_limit: 100,
        write_limit: 100,
        hotspots: vec![
            ResourceHotspot {
                location: "storage_get".to_string(),
                call_count: 2,
                cpu_instructions: 400,
                cpu_percentage: 42.1,
                memory_bytes: 20,
                memory_percentage: 40.0,
            },
            ResourceHotspot {
                location: "call".to_string(),
                call_count: 1,
                cpu_instructions: 300,
                cpu_percentage: 31.6,
                memory_bytes: 10,
                memory_percentage: 20.0,
            },
        ],
        warnings: vec![
            "CPU usage is at 95% of the network limit — consider optimizing".to_string(),
        ],
    }
}

#[test]
fn profile_human_output_renders_usage_bars_and_hotspots() {
    let rendered = render_profile(&sample_profile(), ProfileOutput::Human);

    assert!(rendered.contains("Resource Profile"));
    assert!(rendered.contains("CPU instructions"));
    assert!(rendered.contains("950 / 1,000 (95.0%)"));
    assert!(rendered.contains("Memory"));
    assert!(rendered.contains("50 / 100 (50.0%)"));
    assert!(rendered.contains("Storage read bytes"));
    assert!(rendered.contains("Storage write bytes"));
    assert!(rendered.contains("Hotspots"));
    assert!(rendered.contains("storage_get"));
    assert!(rendered.contains("calls=2"));
    assert!(rendered.contains("Warnings:"));
    assert!(rendered.contains("CPU usage is at 95%"));
}

#[test]
fn profile_json_output_contains_limits_totals_hotspots_and_warnings() {
    let rendered = render_profile(&sample_profile(), ProfileOutput::Json);
    let parsed: serde_json::Value = serde_json::from_str(&rendered).unwrap();

    assert_eq!(parsed["total_cpu"], 950);
    assert_eq!(parsed["cpu_limit"], 1000);
    assert_eq!(parsed["total_memory"], 50);
    assert_eq!(parsed["memory_limit"], 100);
    assert_eq!(parsed["total_read_bytes"], 4);
    assert_eq!(parsed["read_limit"], 100);
    assert_eq!(parsed["total_write_bytes"], 8);
    assert_eq!(parsed["write_limit"], 100);
    assert_eq!(parsed["hotspots"][0]["location"], "storage_get");
    assert_eq!(parsed["hotspots"][1]["call_count"], 1);
    assert_eq!(parsed["warnings"].as_array().unwrap().len(), 1);
}

#[test]
fn profile_compact_output_is_single_line_for_scripts() {
    let rendered = render_profile(&sample_profile(), ProfileOutput::Compact);

    assert!(!rendered.contains('\n'));
    assert!(rendered.starts_with("profile cpu=950/1,000 (95.0%)"));
    assert!(rendered.contains("reads=4/100 (4.0%)"));
    assert!(rendered.contains("writes=8/100 (8.0%)"));
    assert!(rendered.contains("hotspots=2 warnings=1"));
}

#[test]
fn profile_outputs_mark_unavailable_limits_as_not_available() {
    let profile = ResourceProfile {
        total_cpu: 100,
        total_memory: 200,
        total_read_bytes: 3,
        total_write_bytes: 4,
        ..ResourceProfile::default()
    };

    let human = render_profile(&profile, ProfileOutput::Human);
    assert!(human.contains("100 / n/a"));
    assert!(human.contains("200 / n/a"));
    assert!(human.contains("3 / n/a"));
    assert!(human.contains("4 / n/a"));
    assert!(!human.contains('%'));

    let compact = render_profile(&profile, ProfileOutput::Compact);
    assert!(compact.contains("cpu=100/n/a"));
    assert!(compact.contains("memory=200/n/a"));
    assert!(compact.contains("reads=3/n/a"));
    assert!(compact.contains("writes=4/n/a"));
    assert!(!compact.contains('%'));
}

#[test]
fn save_profile_json_writes_the_full_profile() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("profile.json");
    let profile = sample_profile();

    save_profile_json(&profile, &path).unwrap();

    let written = std::fs::read_to_string(&path).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&written).unwrap();
    assert_eq!(parsed["total_cpu"], 950);
    assert_eq!(parsed["hotspots"][0]["location"], "storage_get");
    assert_eq!(parsed["warnings"].as_array().unwrap().len(), 1);
}
