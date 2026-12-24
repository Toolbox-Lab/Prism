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
    }
}
