use crate::OutputFormat;
use grat_core::Network;
use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use toml::{Table, Value};
use url::Url;

const NETWORK_NAMES: [&str; 4] = ["testnet", "mainnet", "futurenet", "standalone"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(String);

impl ConfigError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConfigError {}

/// User configuration loaded from `~/.grat/config.toml` (or `--config-path`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub default_network: Network,
    pub default_output: Option<OutputFormat>,
    pub default_rpc_url: Option<String>,
    pub rpc_urls: HashMap<String, String>,
    pub cache_dir: Option<PathBuf>,
    pub max_cache_size_mb: Option<u64>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            default_network: Network::default(),
            default_output: None,
            default_rpc_url: None,
            rpc_urls: HashMap::new(),
            cache_dir: None,
            max_cache_size_mb: None,
        }
    }
}

impl Config {
    /// Loads configuration from an explicit path, or `~/.grat/config.toml` when omitted.
    /// A missing file yields built-in defaults; unreadable or malformed files are errors.
    pub fn load(path: Option<&Path>) -> Result<Self, ConfigError> {
        let path = path.map(Path::to_path_buf).or_else(default_config_path);
        let Some(path) = path else {
            return Ok(Self::default());
        };

        let contents = match fs::read_to_string(&path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => {
                return Err(ConfigError::new(format!(
                    "failed to read config '{}': {error}",
                    path.display()
                )));
            }
        };
        Self::parse(&contents, &path)
    }

    /// Parses configuration TOML. Accepts both flat keys (`default_network`,
    /// `rpc_urls.testnet`, ...) and the `grat-core` `GratConfig` array shape.
    pub fn parse(contents: &str, path: &Path) -> Result<Self, ConfigError> {
        let value = contents.parse::<Value>().map_err(|error| {
            ConfigError::new(format!(
                "failed to parse config '{}': {error}",
                path.display()
            ))
        })?;
        let root = value.as_table().ok_or_else(|| {
            ConfigError::new(format!("config '{}' must be a TOML table", path.display()))
        })?;

        let mut config = Self::default();
        let mut default_rpc_url = None;
        let mut default_output = None;

        let mut tables: Vec<&Table> = vec![root];
        for section in ["default", "defaults", "cli"] {
            if let Some(Value::Table(table)) = root.get(section) {
                tables.push(table);
            }
        }

        let network_value = first_str(&tables, &["default_network", "network"], "default_network")?;
        if let Some(ref network) = network_value {
            config.default_network = parse_default_network(network)?;
        }

        let rpc_url = first_str(&tables, &["default_rpc_url", "rpc_url"], "rpc_url")?;
        if let Some(url) = rpc_url {
            default_rpc_url = Some(validate_rpc_url(&url, "rpc_url")?);
        }

        let output_value = first_str(&tables, &["default_output", "output"], "output")?;
        if let Some(output) = output_value {
            default_output = Some(output.parse::<OutputFormat>().map_err(|error| {
                ConfigError::new(format!("invalid output format in config: {error}"))
            })?);
        }
        if let Some(Value::Table(output)) = root.get("output") {
            if default_output.is_none() {
                if let Some(format) = first_str(&[output], &["format", "default"], "output.format")?
                {
                    default_output = Some(format.parse::<OutputFormat>().map_err(|error| {
                        ConfigError::new(format!("invalid output format in config: {error}"))
                    })?);
                }
            }
        }

        // `[network]` is also accepted as a section with `default` / `rpc_url` keys.
        let mut network_sections: Vec<&Table> = Vec::new();
        for table in &tables {
            if let Some(Value::Table(network)) = table.get("network") {
                network_sections.push(network);
            }
        }
        for &network in &network_sections {
            if network_value.is_none() {
                if let Some(name) = first_str(&[network], &["default", "name"], "network.default")?
                {
                    config.default_network = parse_default_network(&name)?;
                }
            }
            if default_rpc_url.is_none() {
                if let Some(url) = first_str(&[network], &["rpc_url", "url"], "network.rpc_url")? {
                    default_rpc_url = Some(validate_rpc_url(&url, "network.rpc_url")?);
                }
            }
        }

        config.default_rpc_url = default_rpc_url;
        config.default_output = default_output;
        config.cache_dir = first_str(&tables, &["cache_dir"], "cache_dir")?.map(PathBuf::from);
        if let Some(size) = first_int(&tables, &["max_cache_size_mb"], "max_cache_size_mb")? {
            config.max_cache_size_mb = Some(u64::try_from(size).map_err(|_| {
                ConfigError::new("max_cache_size_mb must be a non-negative integer")
            })?);
        }
        if let Some(Value::Table(cache)) = root.get("cache") {
            if config.cache_dir.is_none() {
                config.cache_dir =
                    first_str(&[cache], &["dir", "path"], "cache.dir")?.map(PathBuf::from);
            }
            if config.max_cache_size_mb.is_none() {
                if let Some(size) = first_int(&[cache], &["max_size_mb"], "cache.max_size_mb")? {
                    config.max_cache_size_mb = Some(u64::try_from(size).map_err(|_| {
                        ConfigError::new("cache.max_size_mb must be a non-negative integer")
                    })?);
                }
            }
        }

        collect_rpc_urls(root, &mut config.rpc_urls)?;
        Ok(config)
    }

    /// Resolves the effective network: CLI flag, then config, then `testnet`.
    pub fn resolve_network(&self, cli_network: Option<Network>) -> Network {
        cli_network.unwrap_or_else(|| self.default_network.clone())
    }

    /// Resolves the effective RPC URL: CLI flag, per-network config, default config, core default.
    pub fn resolve_rpc_url(&self, network: &Network, cli_rpc_url: Option<&Url>) -> String {
        if let Some(url) = cli_rpc_url {
            return url.as_str().to_string();
        }
        if let Some(url) = self.rpc_urls.get(network.as_key()) {
            return url.clone();
        }
        if network.is_local() {
            if let Some(url) = self
                .rpc_urls
                .get("local")
                .or_else(|| self.rpc_urls.get("standalone"))
            {
                return url.clone();
            }
        }
        if let Some(url) = &self.default_rpc_url {
            return url.clone();
        }
        network.default_rpc_url().to_string()
    }

    /// Resolves the effective output format: CLI flag, then config, then `human`.
    pub fn resolve_output(&self, cli_output: Option<OutputFormat>) -> OutputFormat {
        cli_output.or(self.default_output).unwrap_or_default()
    }
}

pub fn default_config_path() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|dirs| dirs.home_dir().join(".grat").join("config.toml"))
}

fn parse_default_network(raw: &str) -> Result<Network, ConfigError> {
    let network = Network::parse(raw)
        .map_err(|error| ConfigError::new(format!("invalid default_network '{raw}': {error}")))?;
    if matches!(network, Network::Custom(_)) {
        return Err(ConfigError::new(format!(
            "invalid default_network '{raw}': expected one of {}",
            NETWORK_NAMES.join(", ")
        )));
    }
    Ok(network)
}

fn validate_rpc_url(raw: &str, label: &str) -> Result<String, ConfigError> {
    let trimmed = raw.trim();
    let url = Url::parse(trimmed)
        .map_err(|error| ConfigError::new(format!("invalid {label} '{raw}': {error}")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(ConfigError::new(format!(
            "invalid {label} '{raw}': URL must use http or https"
        )));
    }
    if url.host_str().is_none() {
        return Err(ConfigError::new(format!(
            "invalid {label} '{raw}': URL is missing a host"
        )));
    }
    Ok(trimmed.to_string())
}

fn first_str(tables: &[&Table], keys: &[&str], label: &str) -> Result<Option<String>, ConfigError> {
    for table in tables {
        for key in keys {
            match table.get(*key) {
                Some(Value::String(value)) => return Ok(Some(value.trim().to_string())),
                Some(Value::Table(_) | Value::Array(_)) => {}
                Some(other) => {
                    return Err(ConfigError::new(format!(
                        "config key '{label}' must be a string, found {}",
                        other.type_str()
                    )));
                }
                None => {}
            }
        }
    }
    Ok(None)
}

fn first_int(tables: &[&Table], keys: &[&str], label: &str) -> Result<Option<i64>, ConfigError> {
    for table in tables {
        for key in keys {
            match table.get(*key) {
                Some(Value::Integer(value)) => return Ok(Some(*value)),
                Some(other) => {
                    return Err(ConfigError::new(format!(
                        "config key '{label}' must be an integer, found {}",
                        other.type_str()
                    )));
                }
                None => {}
            }
        }
    }
    Ok(None)
}

fn entry_url(table: &Table, label: &str) -> Result<Option<String>, ConfigError> {
    first_str(&[table], &["rpc_url", "url", "endpoint"], label)
}

fn normalize_network_key(key: &str) -> String {
    match Network::parse(key) {
        Ok(Network::Mainnet) => "mainnet".to_string(),
        Ok(Network::Testnet) => "testnet".to_string(),
        Ok(Network::Futurenet) => "futurenet".to_string(),
        Ok(Network::Standalone) => "standalone".to_string(),
        _ => key.trim().to_ascii_lowercase(),
    }
}

fn insert_rpc_url(
    map: &mut HashMap<String, String>,
    network_key: &str,
    raw_url: &str,
) -> Result<(), ConfigError> {
    let label = format!("rpc_urls.{network_key}");
    let url = validate_rpc_url(raw_url, &label)?;
    map.insert(normalize_network_key(network_key), url);
    Ok(())
}

fn collect_network_container(
    label: &str,
    value: &Value,
    map: &mut HashMap<String, String>,
) -> Result<(), ConfigError> {
    match value {
        Value::Table(table) => {
            for (network, entry) in table {
                match entry {
                    Value::String(url) => insert_rpc_url(map, network, url)?,
                    Value::Table(table) => {
                        if let Some(url) = entry_url(table, &format!("{label}.{network}.rpc_url"))?
                        {
                            insert_rpc_url(map, network, &url)?;
                        }
                    }
                    other => {
                        return Err(ConfigError::new(format!(
                            "config key '{label}.{network}' must be a string or table, found {}",
                            other.type_str()
                        )));
                    }
                }
            }
        }
        Value::Array(entries) => {
            for (index, entry) in entries.iter().enumerate() {
                let Some(table) = entry.as_table() else {
                    return Err(ConfigError::new(format!(
                        "config key '{label}[{index}]' must be a table"
                    )));
                };
                let Some(network) = first_str(
                    &[table],
                    &["network", "name"],
                    &format!("{label}[{index}].network"),
                )?
                else {
                    continue;
                };
                let Some(url) = entry_url(table, &format!("{label}[{index}].rpc_url"))? else {
                    continue;
                };
                insert_rpc_url(map, &network, &url)?;
            }
        }
        other => {
            return Err(ConfigError::new(format!(
                "config key '{label}' must be a table or array, found {}",
                other.type_str()
            )));
        }
    }
    Ok(())
}

fn collect_rpc_urls(root: &Table, map: &mut HashMap<String, String>) -> Result<(), ConfigError> {
    for key in ["rpc_urls", "networks"] {
        if let Some(value) = root.get(key) {
            collect_network_container(key, value, map)?;
        }
    }

    if let Some(Value::Table(network_table)) = root.get("network") {
        for (key, value) in network_table {
            if matches!(key.as_str(), "default" | "name" | "rpc_url" | "url") {
                continue;
            }
            match value {
                Value::String(url) => insert_rpc_url(map, key, url)?,
                Value::Table(table) => {
                    if let Some(url) = entry_url(table, &format!("network.{key}.rpc_url"))? {
                        insert_rpc_url(map, key, &url)?;
                    }
                }
                _ => {}
            }
        }
    }

    for (key, value) in root {
        if let Some(network) = key.strip_suffix("_rpc_url") {
            if let Value::String(url) = value {
                insert_rpc_url(map, network, url)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(contents: &str) -> Result<Config, ConfigError> {
        Config::parse(contents, Path::new("test-config.toml"))
    }

    #[test]
    fn missing_file_loads_defaults() {
        let path =
            std::env::temp_dir().join(format!("prism-missing-config-{}.toml", std::process::id()));
        let _ = fs::remove_file(&path);
        let config = Config::load(Some(&path)).expect("missing config should use defaults");
        assert_eq!(config, Config::default());
        assert_eq!(config.default_network, Network::Testnet);
    }

    #[test]
    fn parses_flat_config_keys_and_rpc_urls() {
        let config = parse(
            r#"
            default_network = "mainnet"
            default_rpc_url = "https://default.example/rpc"
            output = "json"
            cache_dir = "/tmp/prism-cache"
            max_cache_size_mb = 256

            [rpc_urls]
            testnet = "https://testnet.example/rpc"
            mainnet = "https://mainnet.example/rpc"
            "#,
        )
        .expect("config should parse");

        assert_eq!(config.default_network, Network::Mainnet);
        assert_eq!(config.default_output, Some(OutputFormat::Json));
        assert_eq!(config.cache_dir, Some(PathBuf::from("/tmp/prism-cache")));
        assert_eq!(config.max_cache_size_mb, Some(256));
        assert_eq!(
            config.resolve_rpc_url(&Network::Testnet, None),
            "https://testnet.example/rpc"
        );
        assert_eq!(
            config.resolve_rpc_url(&Network::Mainnet, None),
            "https://mainnet.example/rpc"
        );
        assert_eq!(
            config.resolve_rpc_url(&Network::Futurenet, None),
            "https://default.example/rpc"
        );
    }

    #[test]
    fn parses_core_grat_config_array_shape() {
        let config = parse(
            r#"
            default_network = "mainnet"
            cache_dir = "/var/cache/prism"
            max_cache_size_mb = 128

            [[networks]]
            network = "testnet"
            rpc_url = "https://testnet.example/rpc"
            network_passphrase = "Test SDF Network ; September 2015"

            [[networks]]
            network = "mainnet"
            rpc_url = "https://mainnet.example/rpc"
            network_passphrase = "Public Global Stellar Network ; September 2015"
            "#,
        )
        .expect("config should parse");

        assert_eq!(config.default_network, Network::Mainnet);
        assert_eq!(
            config.resolve_rpc_url(&Network::Mainnet, None),
            "https://mainnet.example/rpc"
        );
        assert_eq!(
            config.resolve_rpc_url(&Network::Testnet, None),
            "https://testnet.example/rpc"
        );
    }

    #[test]
    fn parses_network_tables_and_cli_overrides() {
        let config = parse(
            r#"
            [default]
            network = "futurenet"
            output = "compact"

            [networks.standalone]
            rpc_url = "http://127.0.0.1:9000/rpc"
            "#,
        )
        .expect("config should parse");

        assert_eq!(config.default_network, Network::Futurenet);
        assert_eq!(config.resolve_output(None), OutputFormat::Compact);
        assert_eq!(
            config.resolve_rpc_url(&Network::Standalone, None),
            "http://127.0.0.1:9000/rpc"
        );

        let cli_url = Url::parse("https://override.example/rpc").unwrap();
        assert_eq!(
            config.resolve_rpc_url(&Network::Standalone, Some(&cli_url)),
            "https://override.example/rpc"
        );
        assert_eq!(
            config.resolve_output(Some(OutputFormat::Short)),
            OutputFormat::Short
        );
        assert_eq!(
            config.resolve_network(Some(Network::Standalone)),
            Network::Standalone
        );
    }

    #[test]
    fn defaults_rpc_urls_match_core_when_unconfigured() {
        let config = Config::default();
        assert_eq!(
            config.resolve_rpc_url(&Network::Mainnet, None),
            "https://soroban-mainnet.stellar.org"
        );
        assert_eq!(
            config.resolve_rpc_url(&Network::Testnet, None),
            "https://soroban-testnet.stellar.org"
        );
        assert_eq!(
            config.resolve_rpc_url(&Network::Futurenet, None),
            "https://rpc-futurenet.stellar.org"
        );
        assert_eq!(
            config.resolve_rpc_url(&Network::Standalone, None),
            "http://127.0.0.1:8000/rpc"
        );
        assert_eq!(config.resolve_output(None), OutputFormat::Human);
        assert_eq!(config.resolve_network(None), Network::Testnet);
    }

    #[test]
    fn rejects_invalid_config_values() {
        assert!(parse("default_network = \"not-a-network\"").is_err());
        assert!(parse("default_network = 42").is_err());
        assert!(parse("rpc_urls = { testnet = \"not a url\" }").is_err());
        assert!(parse("rpc_urls = { testnet = \"ftp://example.com\" }").is_err());
        assert!(parse("output = \"xml\"").is_err());
        assert!(parse("max_cache_size_mb = -1").is_err());
        assert!(parse("default_network = ").is_err());
    }

    #[test]
    fn load_reads_explicit_file() {
        let path = std::env::temp_dir().join(format!(
            "prism-config-{}-{}.toml",
            std::process::id(),
            std::thread::current().name().unwrap_or("test").len()
        ));
        fs::write(&path, "default_network = \"futurenet\"\n").unwrap();
        let config = Config::load(Some(&path)).expect("explicit config should load");
        let _ = fs::remove_file(&path);
        assert_eq!(config.default_network, Network::Futurenet);
    }
}
