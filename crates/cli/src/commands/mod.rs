pub mod diff;
pub mod inspect;
pub mod profile;
pub mod trace;

use anyhow::Result;
use grat_core::network::config::{Network, NetworkConfig};

/// Resolve the CLI network selector and optional RPC override into a concrete
/// [`NetworkConfig`].
pub fn resolve_network_config(network: &str, rpc_url: Option<&str>) -> Result<NetworkConfig> {
    let trimmed = network.trim();
    let is_custom_url = trimmed.starts_with("http://") || trimmed.starts_with("https://");
    let target = if is_custom_url {
        Network::Testnet
    } else {
        Network::parse(trimmed)?
    };
    let mut config = NetworkConfig::for_network(target);

    if is_custom_url {
        config.rpc_url = trimmed.to_string();
    }

    if let Some(url) = rpc_url {
        config.rpc_url = url.trim().to_string();
    }

    Ok(config)
}
