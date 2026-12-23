pub mod diff;
pub mod inspect;
pub mod profile;
pub mod trace;

use anyhow::Result;
use grat_core::network::config::{Network, NetworkConfig};

/// Resolve the CLI network selector and optional RPC override into a concrete
/// [`NetworkConfig`].
pub fn resolve_network_config(network: &str, rpc_url: Option<&str>) -> Result<NetworkConfig> {
    let target = Network::parse(network)?;
    let mut config = NetworkConfig::for_network(target);

    if let Some(url) = rpc_url {
        config.rpc_url = url.trim().to_string();
    }

    Ok(config)
}
