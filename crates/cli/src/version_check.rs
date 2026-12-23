use colored::Colorize;
use std::time::Duration;

const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/Toolbox-Lab/Prism/releases/latest";

/// Checks the latest GitHub release and prints an update notice when a newer version exists.
/// Failures are quiet: update checks must never break the command the user actually ran.
pub async fn check_for_updates(offline: bool) -> Option<String> {
    if offline {
        tracing::debug!("Offline mode enabled, skipping version check");
        return None;
    }

    let latest = match fetch_latest_version().await {
        Ok(version) => version,
        Err(error) => {
            tracing::debug!(%error, "Version check failed");
            return None;
        }
    };

    let current = env!("CARGO_PKG_VERSION");
    if is_newer(&latest, current) {
        let version = latest.trim_start_matches(['v', 'V']);
        eprintln!(
            "{} A new version of Prism is available: v{version} (current v{current}).",
            "Update:".yellow().bold()
        );
    }
    Some(latest)
}

async fn fetch_latest_version() -> Result<String, String> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("prism/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(3))
        .build()
        .map_err(|error| error.to_string())?;

    let response = client
        .get(LATEST_RELEASE_URL)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status()));
    }

    let payload: serde_json::Value = response.json().await.map_err(|error| error.to_string())?;
    payload
        .get("tag_name")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| "release response did not include tag_name".to_string())
}

fn parse_version(version: &str) -> Option<(u64, u64, u64)> {
    let core = version
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semantic_versions() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("0.1.1", "0.1.0"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(!is_newer("nightly", "0.1.0"));
        assert!(!is_newer("0.2.0", "dev"));
    }

    #[test]
    fn parses_release_tags() {
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.2.3-beta.1"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("1.2.3.4"), None);
    }
}
