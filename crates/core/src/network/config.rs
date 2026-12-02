use crate::error::{GratError, GratResult};
use crate::rpc::jsonrpc::{GetHealthParams, JsonRpcRequest, JsonRpcTransport};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

const MAINNET_RPC_URL: &str = "https://soroban-mainnet.stellar.org";
const TESTNET_RPC_URL: &str = "https://soroban-testnet.stellar.org";
const FUTURENET_RPC_URL: &str = "https://rpc-futurenet.stellar.org";
const LOCAL_RPC_URL: &str = "http://127.0.0.1:8000/rpc";

const MAINNET_PASSPHRASE: &str = "Public Global Stellar Network ; September 2015";
const TESTNET_PASSPHRASE: &str = "Test SDF Network ; September 2015";
const FUTURENET_PASSPHRASE: &str = "Test SDF Future Network ; October 2022";
const LOCAL_PASSPHRASE: &str = "Standalone Network ; February 2017";

const MAINNET_ARCHIVE_URLS: [&str; 3] = [
    "https://history.stellar.org/prd/core-live/core_live_001",
    "https://history.stellar.org/prd/core-live/core_live_002",
    "https://history.stellar.org/prd/core-live/core_live_003",
];
const TESTNET_ARCHIVE_URLS: [&str; 3] = [
    "https://history.stellar.org/prd/core-testnet/core_testnet_001",
    "https://history.stellar.org/prd/core-testnet/core_testnet_002",
    "https://history.stellar.org/prd/core-testnet/core_testnet_003",
];
const FUTURENET_ARCHIVE_URLS: [&str; 1] = ["https://history-futurenet.stellar.org"];

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum Network {
    Mainnet,
    #[default]
    Testnet,
    Futurenet,
    Standalone,
    Custom(String),
}

impl Network {
    pub const LOCAL: &str = "local";

    pub fn parse(value: &str) -> GratResult<Self> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(GratError::ConfigError(
                "network selector cannot be empty".to_string(),
            ));
        }

        let normalized = trimmed.to_ascii_lowercase();
        let network = match normalized.as_str() {
            "mainnet" | "main" | "pubnet" | "public" => Self::Mainnet,
            "testnet" | "test" => Self::Testnet,
            "futurenet" | "future" => Self::Futurenet,
            "local" | "localhost" | "standalone" => Self::Standalone,
            _ if trimmed.starts_with("http://") || trimmed.starts_with("https://") => {
                Self::Custom(trimmed.to_string())
            }
            _ => Self::Custom(trimmed.to_string()),
        };

        Ok(network)
    }

    pub fn as_key(&self) -> &str {
        match self {
            Self::Mainnet => "mainnet",
            Self::Testnet => "testnet",
            Self::Futurenet => "futurenet",
            Self::Standalone => "standalone",
            Self::Custom(name) => name.as_str(),
        }
    }

    pub fn is_local(&self) -> bool {
        matches!(self, Self::Standalone)
            || matches!(self, Self::Custom(name) if name.eq_ignore_ascii_case(Self::LOCAL))
    }

    pub fn config(&self) -> NetworkConfig {
        NetworkConfig::for_network(self.clone())
    }

    pub fn passphrase(&self) -> &str {
        match self {
            Self::Mainnet => MAINNET_PASSPHRASE,
            Self::Testnet => TESTNET_PASSPHRASE,
            Self::Futurenet => FUTURENET_PASSPHRASE,
            Self::Standalone | Self::Custom(_) => LOCAL_PASSPHRASE,
        }
    }

    pub fn default_rpc_url(&self) -> &str {
        match self {
            Self::Mainnet => MAINNET_RPC_URL,
            Self::Testnet => TESTNET_RPC_URL,
            Self::Futurenet => FUTURENET_RPC_URL,
            Self::Standalone | Self::Custom(_) => LOCAL_RPC_URL,
        }
    }
}

impl fmt::Display for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_key())
    }
}

impl FromStr for Network {
    type Err = GratError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl Serialize for Network {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(self.as_key())
    }
}

impl<'de> Deserialize<'de> for Network {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::parse(&value).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkConfig {
    pub network: Network,

    pub rpc_url: String,

    pub network_passphrase: String,

    pub archive_urls: Vec<String>,

    pub api_key: Option<String>,

    pub request_timeout_secs: u64,

    #[serde(default)]
    pub no_cache: bool,
}

impl NetworkConfig {
    pub fn testnet() -> Self {
        Self {
            network: Network::Testnet,
            rpc_url: TESTNET_RPC_URL.to_string(),
            network_passphrase: TESTNET_PASSPHRASE.to_string(),
            archive_urls: TESTNET_ARCHIVE_URLS
                .iter()
                .map(|url| (*url).to_string())
                .collect(),
            api_key: None,
            request_timeout_secs: 30,
            no_cache: false,
        }
    }

    pub fn mainnet() -> Self {
        Self {
            network: Network::Mainnet,
            rpc_url: MAINNET_RPC_URL.to_string(),
            network_passphrase: MAINNET_PASSPHRASE.to_string(),
            archive_urls: MAINNET_ARCHIVE_URLS
                .iter()
                .map(|url| (*url).to_string())
                .collect(),
            api_key: None,
            request_timeout_secs: 30,
            no_cache: false,
        }
    }

    pub fn futurenet() -> Self {
        Self {
            network: Network::Futurenet,
            rpc_url: FUTURENET_RPC_URL.to_string(),
            network_passphrase: FUTURENET_PASSPHRASE.to_string(),
            archive_urls: FUTURENET_ARCHIVE_URLS
                .iter()
                .map(|url| (*url).to_string())
                .collect(),
            api_key: None,
            request_timeout_secs: 30,
            no_cache: false,
        }
    }

    pub fn local() -> Self {
        Self {
            network: Network::Standalone,
            rpc_url: LOCAL_RPC_URL.to_string(),
            network_passphrase: LOCAL_PASSPHRASE.to_string(),
            archive_urls: Vec::new(),
            api_key: None,
            request_timeout_secs: 30,
            no_cache: false,
        }
    }

    pub fn custom(
        network_name: impl Into<String>,
        rpc_url: impl Into<String>,
        passphrase: impl Into<String>,
    ) -> Self {
        Self {
            network: Network::Custom(network_name.into()),
            rpc_url: rpc_url.into(),
            network_passphrase: passphrase.into(),
            archive_urls: Vec::new(),
            api_key: None,
            request_timeout_secs: 30,
            no_cache: false,
        }
    }

    pub fn with_archive_urls(mut self, archive_urls: Vec<String>) -> Self {
        self.archive_urls = archive_urls;
        self
    }

    pub fn for_network(network: Network) -> Self {
        match network {
            Network::Mainnet => Self::mainnet(),
            Network::Testnet => Self::testnet(),
            Network::Futurenet => Self::futurenet(),
            Network::Standalone => Self::local(),
            Network::Custom(name) if name.eq_ignore_ascii_case(Network::LOCAL) => Self::local(),
            Network::Custom(name)
                if name.starts_with("http://") || name.starts_with("https://") =>
            {
                Self::custom(name.clone(), name, "")
            }
            Network::Custom(name) => Self::custom(name, "", ""),
        }
    }
}

pub fn resolve_network(network_str: &str) -> NetworkConfig {
    match resolve_network_target(network_str) {
        Ok(network) => NetworkConfig::for_network(network),
        Err(error) => {
            tracing::warn!(%error, network = network_str, "Unknown network, defaulting to testnet");
            NetworkConfig::testnet()
        }
    }
}

pub fn resolve_network_target(network_str: &str) -> GratResult<Network> {
    Network::parse(network_str)
}

pub fn default_network() -> NetworkConfig {
    Network::default().config()
}

#[allow(dead_code)]
pub async fn validate_network(config: &NetworkConfig) -> bool {
    let transport = JsonRpcTransport::new(&config.rpc_url, 0);
    let req = JsonRpcRequest::new(1, "getHealth", GetHealthParams {});
    transport.call::<_, serde_json::Value>(&req).await.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_builtin_network_aliases() {
        assert_eq!(Network::parse("main").unwrap(), Network::Mainnet);
        assert_eq!(Network::parse("testnet").unwrap(), Network::Testnet);
        assert_eq!(Network::parse("future").unwrap(), Network::Futurenet);
    }

    #[test]
    fn parses_local_aliases_as_standalone_network() {
        assert_eq!(Network::parse("standalone").unwrap(), Network::Standalone);
        assert_eq!(Network::parse("local").unwrap(), Network::Standalone);
        assert_eq!(Network::parse("localhost").unwrap(), Network::Standalone);
        assert!(Network::parse("local").unwrap().is_local());
    }

    #[test]
    fn resolves_local_network_defaults() {
        let config = resolve_network("local");

        assert_eq!(config.network, Network::Standalone);
        assert!(config.network.is_local());
        assert_eq!(config.rpc_url, LOCAL_RPC_URL);
        assert_eq!(config.network_passphrase, LOCAL_PASSPHRASE);
        assert!(config.archive_urls.is_empty());
    }

    #[test]
    fn standalone_config_round_trips_through_serde() {
        let config = Network::Standalone.config();
        assert_eq!(config.network, Network::Standalone);

        let json = serde_json::to_string(&config).expect("config should serialize");
        let parsed: NetworkConfig = serde_json::from_str(&json).expect("config should parse");

        assert_eq!(parsed.network, Network::Standalone);
        assert_eq!(parsed.rpc_url, LOCAL_RPC_URL);
    }

    #[test]
    fn resolves_custom_rpc_url_without_losing_identity() {
        let rpc_url = "http://127.0.0.1:9000/rpc";
        let config = resolve_network(rpc_url);

        assert_eq!(config.network, Network::Custom(rpc_url.to_string()));
        assert_eq!(config.rpc_url, rpc_url);
        assert!(config.network_passphrase.is_empty());
    }

    #[test]
    fn serializes_network_as_string_key() {
        let serialized = serde_json::to_string(&Network::Custom("local-dev".to_string()))
            .expect("network should serialize");
        assert_eq!(serialized, "\"local-dev\"");

        let parsed: Network = serde_json::from_str("\"testnet\"").expect("network should parse");
        assert_eq!(parsed, Network::Testnet);
    }
}
