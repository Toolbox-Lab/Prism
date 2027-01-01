//! `grat auth <status|login|logout>` - manage stored credentials.
//!
//! Credentials are kept in the per-user config directory as JSON with
//! owner-only permissions on Unix. They are sent as a bearer token to
//! authenticated RPC endpoints.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(clap::Subcommand, Debug)]
pub enum AuthCommands {
    /// Show stored credentials (masked)
    Status,
    /// Store an RPC bearer token
    Login {
        /// Token value; prompted for when omitted
        #[arg(long)]
        token: Option<String>,
    },
    /// Remove stored credentials
    Logout,
}

#[derive(clap::Args, Debug)]
pub struct AuthArgs {
    #[command(subcommand)]
    pub command: AuthCommands,
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct StoredCredentials {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rpc_token: Option<String>,
}

/// Location of the credential file, following the same project directory
/// convention as the cache and taxonomy storage.
pub fn credentials_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("dev", "grat", "grat")
        .map(|dirs| dirs.config_dir().join("credentials.json"))
}

pub fn load_credentials(path: &Path) -> anyhow::Result<StoredCredentials> {
    match std::fs::read_to_string(path) {
        Ok(content) => Ok(serde_json::from_str(&content)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(StoredCredentials::default())
        }
        Err(error) => Err(error.into()),
    }
}

pub fn save_credentials(path: &Path, credentials: &StoredCredentials) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_vec_pretty(credentials)?)?;
    restrict_permissions(path)?;
    Ok(())
}

#[cfg(unix)]
fn restrict_permissions(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) -> std::io::Result<()> {
    // Windows has no POSIX mode bits; the file inherits the user profile ACL.
    Ok(())
}

/// Show only enough of a secret to recognise it.
pub fn mask_token(token: &str) -> String {
    let characters: Vec<char> = token.chars().collect();
    if characters.len() <= 8 {
        return "*".repeat(characters.len());
    }
    let head: String = characters[..4].iter().collect();
    let tail: String = characters[characters.len() - 4..].iter().collect();
    format!("{head}...{tail}")
}

pub fn run(args: &AuthArgs) -> anyhow::Result<()> {
    let path = credentials_path()
        .ok_or_else(|| anyhow::anyhow!("could not determine the credential file path"))?;
    let mut credentials = load_credentials(&path)?;

    match &args.command {
        AuthCommands::Status => {
            println!("credential file: {}", path.display());
            match &credentials.rpc_token {
                Some(token) => println!("rpc token: {}", mask_token(token)),
                None => println!("rpc token: not set (run `grat auth login`)"),
            }
        }
        AuthCommands::Login { token } => {
            let token = match token {
                Some(token) => token.clone(),
                None => rpassword::prompt_password("RPC token: ")?,
            };
            if token.trim().is_empty() {
                anyhow::bail!("refusing to store an empty token");
            }
            credentials.rpc_token = Some(token.trim().to_string());
            save_credentials(&path, &credentials)?;
            println!("stored rpc token in {}", path.display());
        }
        AuthCommands::Logout => {
            credentials.rpc_token = None;
            save_credentials(&path, &credentials)?;
            println!("removed stored credentials from {}", path.display());
        }
    }

    Ok(())
use anyhow::{anyhow, Context, Result};
use clap::{Args, Subcommand};
use dialoguer::Select;
use rpassword::prompt_password;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Args)]
pub struct AuthArgs {
    #[command(subcommand)]
    pub command: AuthCommands,
}

#[derive(Subcommand)]
pub enum AuthCommands {
    Login {
        #[arg(long)]
        provider: Option<String>,

        #[arg(long)]
        config_path: Option<PathBuf>,
    },
    Logout {
        #[arg(long)]
        provider: Option<String>,

        #[arg(long)]
        config_path: Option<PathBuf>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AuthConfig {
    #[serde(default)]
    credentials: HashMap<String, String>,
}

pub async fn run(args: AuthArgs, output_format: &str) -> Result<()> {
    match args.command {
        AuthCommands::Login {
            provider,
            config_path,
        } => login(provider, config_path, output_format),
        AuthCommands::Logout {
            provider,
            config_path,
        } => logout(provider, config_path, output_format),
    }
}

fn login(
    provider_param: Option<String>,
    config_path: Option<PathBuf>,
    output_format: &str,
) -> Result<()> {
    let palette = crate::output::theme::ColorPalette::default();
    let provider = match provider_param {
        Some(provider) => provider,
        None => select_provider_interactive()?,
    };
    let provider = normalize_provider_name(&provider)?;
    let prompt = format!(
        "Enter API key or token for {}: ",
        palette.success_text(&provider)
    );
    let api_key = prompt_password(&prompt)?;
    if api_key.trim().is_empty() {
        return Err(anyhow!("API key cannot be empty"));
    }

    let config_file = get_config_path(config_path)?;
    let mut config = load_auth_config(&config_file)?;
    config.credentials.insert(provider.clone(), api_key);
    save_auth_config(&config, &config_file)?;

    if is_json_output(output_format) {
        let payload = serde_json::json!({
            "status": "ok",
            "action": "login",
            "provider": provider,
            "saved": true,
        });
        println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        println!(
            "✓ Credentials for {} saved.",
            palette.success_text(&provider)
        );
    }
    Ok(())
}

fn logout(
    provider_param: Option<String>,
    config_path: Option<PathBuf>,
    output_format: &str,
) -> Result<()> {
    let palette = crate::output::theme::ColorPalette::default();
    let config_file = get_config_path(config_path)?;
    let provider = match provider_param {
        Some(provider) => provider,
        None => select_provider_for_logout(&config_file)?,
    };
    let provider = normalize_provider_name(&provider)?;
    let mut config = load_auth_config(&config_file)?;
    let removed = config.credentials.remove(&provider).is_some();
    if removed {
        save_auth_config(&config, &config_file)?;
    }

    if is_json_output(output_format) {
        let payload = serde_json::json!({
            "status": "ok",
            "action": "logout",
            "provider": provider,
            "removed": removed,
        });
        println!("{}", serde_json::to_string_pretty(&payload)?);
    } else if removed {
        println!(
            "✓ Credentials for {} removed.",
            palette.success_text(&provider)
        );
    } else {
        println!(
            "No credentials found for {}.",
            palette.warning_text(&provider)
        );
    }
    Ok(())
}

fn is_json_output(output_format: &str) -> bool {
    matches!(
        crate::output::OutputFormat::parse(output_format),
        crate::output::OutputFormat::Json
    )
}

fn select_provider_interactive() -> Result<String> {
    let items = vec!["Blockdaemon", "NowNodes", "Custom"];
    let selection = Select::new()
        .with_prompt("Select your API provider:")
        .items(&items)
        .interact()?;

    match selection {
        0 => Ok("Blockdaemon".to_string()),
        1 => Ok("NowNodes".to_string()),
        2 => prompt_custom_provider(),
        _ => Err(anyhow!("Invalid provider selection")),
    }
}

fn select_provider_for_logout(config_file: &Path) -> Result<String> {
    let mut items: Vec<String> = vec![
        "Blockdaemon".to_string(),
        "NowNodes".to_string(),
        "Custom".to_string(),
    ];
    let config = load_auth_config(config_file)?;
    for provider in config.credentials.keys() {
        if !items.iter().any(|item| item == provider) {
            items.push(provider.clone());
        }
    }

    let selection = Select::new()
        .with_prompt("Select provider to logout:")
        .items(&items)
        .interact()?;

    match selection {
        0 => Ok("Blockdaemon".to_string()),
        1 => Ok("NowNodes".to_string()),
        2 => prompt_custom_provider(),
        index => items
            .get(index)
            .cloned()
            .ok_or_else(|| anyhow!("Invalid provider selection")),
    }
}

fn prompt_custom_provider() -> Result<String> {
    use dialoguer::Input;

    Ok(Input::new()
        .with_prompt("Enter custom provider name:")
        .interact_text()?)
}

#[allow(dead_code)]
pub fn get_credential(provider: &str) -> Result<Option<String>> {
    let provider = normalize_provider_name(provider)?;
    let config = load_auth_config(&get_config_path(None)?)?;
    Ok(config.credentials.get(&provider).cloned())
}

fn load_auth_config(config_file: &Path) -> Result<AuthConfig> {
    let content = match fs::read(config_file) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(AuthConfig::default());
        }
        Err(error) => {
            return Err(error).with_context(|| {
                format!("Failed to read auth config at {}", config_file.display())
            });
        }
    };
    serde_json::from_slice(&content)
        .with_context(|| format!("Failed to parse auth config at {}", config_file.display()))
}

fn save_auth_config(config: &AuthConfig, config_file: &Path) -> Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

    if let Some(parent) = config_file.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create config directory {}", parent.display()))?;
        #[cfg(unix)]
        if let Some(home_dir) = dirs::home_dir() {
            let grat_dir = home_dir.join(".grat");
            if parent == grat_dir {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(parent, fs::Permissions::from_mode(0o700)).with_context(
                    || format!("Failed to restrict permissions on {}", parent.display()),
                )?;
            }
        }
    }

    let content = serde_json::to_vec_pretty(config).context("Failed to serialize auth config")?;
    let parent = config_file.parent().unwrap_or_else(|| Path::new("."));
    let file_name = config_file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("auth.json");
    let temp_id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let temp_path = parent.join(format!(
        ".{file_name}.{}.{}.tmp",
        std::process::id(),
        temp_id
    ));

    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    let write_result = (|| -> Result<()> {
        let mut file = options.open(&temp_path).with_context(|| {
            format!(
                "Failed to create private auth config at {}",
                temp_path.display()
            )
        })?;
        file.write_all(&content)
            .with_context(|| format!("Failed to write auth config at {}", config_file.display()))?;
        file.flush()
            .with_context(|| format!("Failed to flush auth config at {}", config_file.display()))?;
        drop(file);
        fs::rename(&temp_path, config_file).with_context(|| {
            format!("Failed to replace auth config at {}", config_file.display())
        })?;
        Ok(())
    })();

    if write_result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    write_result
}

fn get_config_path(override_path: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(path) = override_path {
        return Ok(path);
    }

    let home_dir = dirs::home_dir().ok_or_else(|| anyhow!("Could not determine home directory"))?;
    Ok(home_dir.join(".grat").join("auth.json"))
}

fn normalize_provider_name(provider: &str) -> Result<String> {
    let provider = provider.trim();
    if provider.is_empty() {
        return Err(anyhow!("Provider name cannot be empty"));
    }
    Ok(provider.to_lowercase().replace(' ', "-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_all_but_the_edges_of_a_token() {
        assert_eq!(mask_token("abcdefghijkl"), "abcd...ijkl");
        assert_eq!(mask_token("short"), "*****");
    }

    #[test]
    fn round_trips_credentials_through_json() {
        let dir = std::env::temp_dir().join(format!("grat-auth-test-{}", std::process::id()));
        let path = dir.join("credentials.json");
        let credentials = StoredCredentials {
            rpc_token: Some("secret-token".to_string()),
        };

        save_credentials(&path, &credentials).unwrap();
        assert_eq!(load_credentials(&path).unwrap(), credentials);
        assert_eq!(
            load_credentials(&dir.join("missing.json")).unwrap(),
            StoredCredentials::default()
        );

        let _ = std::fs::remove_dir_all(dir);
    use tempfile::TempDir;

    #[test]
    fn auth_config_round_trips_as_json() {
        let temp_dir = TempDir::new().unwrap();
        let config_path = temp_dir.path().join("auth.json");
        let config = AuthConfig {
            credentials: HashMap::from([("test-provider".to_string(), "secret".to_string())]),
        };

        save_auth_config(&config, &config_path).unwrap();
        let loaded = load_auth_config(&config_path).unwrap();

        assert_eq!(
            loaded.credentials.get("test-provider"),
            Some(&"secret".to_string())
        );
    }

    #[cfg(unix)]
    #[test]
    fn auth_config_is_written_with_restricted_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let temp_dir = TempDir::new().unwrap();
        let config_path = temp_dir.path().join("private").join("auth.json");
        save_auth_config(&AuthConfig::default(), &config_path).unwrap();

        assert_eq!(
            fs::metadata(config_path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn default_auth_config_is_in_grat_home_directory() {
        let path = get_config_path(None).unwrap();
        assert_eq!(
            path,
            dirs::home_dir().unwrap().join(".grat").join("auth.json")
        );
    }

    #[test]
    fn normalize_provider_name_rejects_empty_names() {
        assert!(normalize_provider_name("  ").is_err());
        assert_eq!(
            normalize_provider_name("Custom Provider").unwrap(),
            "custom-provider"
        );
    }
}
