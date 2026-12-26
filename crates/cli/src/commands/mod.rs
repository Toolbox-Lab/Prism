pub mod batch;
pub mod decode;
pub mod diff;
pub mod export;
pub mod history;
pub mod inspect;
pub mod profile;
pub mod replay;
pub mod trace;
pub mod whatif;

use anyhow::Result;
use grat_core::network::config::{Network, NetworkConfig};

/// Resolve the CLI network selector and optional RPC override into a concrete
/// [`NetworkConfig`].
pub fn resolve_network_config(network: &str, rpc_url: Option<&str>) -> Result<NetworkConfig> {
    resolve_network_config_with_passphrase(network, rpc_url, None)
}

/// Resolve the CLI network selector, optional RPC override, and optional
/// explicit network passphrase into a concrete [`NetworkConfig`].
pub fn resolve_network_config_with_passphrase(
    network: &str,
    rpc_url: Option<&str>,
    passphrase: Option<&str>,
) -> Result<NetworkConfig> {
    let trimmed = network.trim();
    let is_custom_url = trimmed.starts_with("http://") || trimmed.starts_with("https://");
    let target = Network::parse(trimmed)?;
    let mut config = NetworkConfig::for_network(target);

    if is_custom_url {
        if let Some(provided) = passphrase.map(str::trim).filter(|value| !value.is_empty()) {
            config.network_passphrase = provided.to_string();
        }
        if config.network_passphrase.is_empty() {
            anyhow::bail!(
                "custom network URL requires an explicit passphrase (--network-passphrase or GRAT_NETWORK_PASSPHRASE)"
            );
        }
    }

    if let Some(url) = rpc_url {
        config.rpc_url = url.trim().to_string();
    }

    Ok(config)
}
