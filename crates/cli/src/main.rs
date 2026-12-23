mod commands;
mod config;
mod output;
mod ui;
mod version_check;

use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use clap_complete::{generate, Shell};
use config::Config;
use grat_core::types::config::NetworkConfig;
use grat_core::Network;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
use std::str::FromStr;
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub enum OutputFormat {
    #[default]
    Human,
    Json,
    Compact,
    Short,
}

impl OutputFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Json => "json",
            Self::Compact => "compact",
            Self::Short => "short",
        }
    }
}

impl FromStr for OutputFormat {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "human" => Ok(Self::Human),
            "json" => Ok(Self::Json),
            "compact" => Ok(Self::Compact),
            "short" => Ok(Self::Short),
            other => Err(format!(
                "unknown output format '{other}' (expected human, json, compact, or short)"
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum NetworkArg {
    Testnet,
    Mainnet,
    Futurenet,
    Standalone,
}

impl NetworkArg {
    pub const fn to_network(self) -> Network {
        match self {
            Self::Testnet => Network::Testnet,
            Self::Mainnet => Network::Mainnet,
            Self::Futurenet => Network::Futurenet,
            Self::Standalone => Network::Standalone,
        }
    }
}

fn parse_rpc_url(raw: &str) -> Result<Url, String> {
    let url = Url::parse(raw).map_err(|error| format!("invalid RPC URL '{raw}': {error}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!(
            "invalid RPC URL '{raw}': URL must use http or https"
        ));
    }
    if url.host_str().is_none() {
        return Err(format!("invalid RPC URL '{raw}': URL is missing a host"));
    }
    Ok(url)
}

/// Prism — Soroban transaction debugger.
#[derive(Debug, Parser)]
#[command(
    name = "prism",
    version,
    about = "Soroban Transaction Debugger — From cryptic error to root cause in one command.",
    arg_required_else_help = true
)]
pub struct Cli {
    /// Output format
    #[arg(
        long,
        global = true,
        value_enum,
        value_name = "FORMAT",
        help = "Output format [default: human]"
    )]
    pub output: Option<OutputFormat>,

    /// Stellar network to target
    #[arg(
        long,
        short = 'n',
        global = true,
        value_enum,
        value_name = "NETWORK",
        help = "Stellar network [default: testnet]"
    )]
    pub network: Option<NetworkArg>,

    /// Custom Soroban RPC endpoint
    #[arg(long, global = true, value_parser = parse_rpc_url, value_name = "URL")]
    pub rpc_url: Option<Url>,

    /// Save JSON command output to a file
    #[arg(long, global = true, value_name = "PATH")]
    pub save: Option<PathBuf>,

    /// Configuration file path (overrides ~/.grat/config.toml)
    #[arg(long, global = true, value_name = "PATH")]
    pub config_path: Option<PathBuf>,

    /// Disable all network access
    #[arg(long, global = true)]
    pub offline: bool,

    /// Bypass the local cache
    #[arg(long, global = true)]
    pub no_cache: bool,

    /// Disable colored output
    #[arg(long, global = true)]
    pub no_color: bool,

    /// Increase logging verbosity (repeatable)
    #[arg(long, short = 'v', global = true, action = clap::ArgAction::Count)]
    pub verbose: u8,

    /// Suppress non-error output
    #[arg(long, short = 'q', global = true)]
    pub quiet: bool,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Decode a transaction failure and identify the root cause
    Decode(commands::decode::DecodeArgs),
    /// Decode multiple transactions and print a batch summary
    Batch(commands::batch::BatchArgs),
    /// Replay a historical transaction and show a hierarchical execution timeline
    Trace(TxHashArgs),
    /// Replay a historical transaction offline, optionally in the interactive TUI
    Replay(commands::replay::ReplayArgs),
    /// Identify resource consumption hotspots in contract execution
    Profile(TxHashArgs),
    /// View full transaction context including arguments, auth, and fees
    Inspect(TxHashArgs),
    /// View ledger state changes before and after transaction execution
    Diff(DiffArgs),
    /// Re-simulate a transaction with modified inputs and compare outcomes
    Whatif(commands::whatif::WhatIfArgs),
    /// Export a transaction as a standalone Rust regression test
    Export(commands::export::ExportArgs),
    /// Start the WebSocket server for real-time trace streaming
    Serve(ServeArgs),
    /// Manage the local Error Taxonomy Database
    Db(DbArgs),
    /// Generate shell completion scripts
    #[command(alias = "completion")]
    Completions(CompletionsArgs),
}

#[derive(Debug, Args)]
pub struct TxHashArgs {
    /// 64-character hex transaction hash
    #[arg(value_name = "TX_HASH")]
    pub tx_hash: String,
}

#[derive(Debug, Args)]
pub struct DiffArgs {
    /// 64-character hex transaction hash
    #[arg(value_name = "TX_HASH")]
    pub tx_hash: String,

    /// Show raw XDR instead of decoded values
    #[arg(long)]
    pub xdr: bool,
}

#[derive(Debug, Args)]
pub struct ServeArgs {
    /// Port to listen on
    #[arg(long, default_value_t = 8080, env = "GRAT_WS_PORT")]
    pub port: u16,

    /// Host address to bind
    #[arg(long, default_value = "127.0.0.1", env = "GRAT_WS_HOST")]
    pub host: String,
}

#[derive(Debug, Args)]
pub struct DbArgs {
    #[command(subcommand)]
    pub command: DbCommand,
}

#[derive(Debug, Subcommand)]
pub enum DbCommand {
    /// Download the latest Error Taxonomy Database
    Update,
}

#[derive(Debug, Args)]
pub struct CompletionsArgs {
    /// Shell to generate completions for
    #[arg(value_name = "SHELL")]
    pub shell: Shell,
}

struct Emitted {
    text: String,
    json: String,
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();

    if cli.no_color {
        colored::control::set_override(false);
    }
    init_tracing(&cli);

    if let Commands::Completions(args) = &cli.command {
        return run_completions(args);
    }

    let config = match Config::load(cli.config_path.as_deref()) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::from(2);
        }
    };

    let network = config.resolve_network(cli.network.map(NetworkArg::to_network));
    let rpc_url = config.resolve_rpc_url(&network, cli.rpc_url.as_ref());
    let output = config.resolve_output(cli.output);

    // Background maintenance must never block or fail the requested command.
    spawn_background_tasks(cli.offline);

    tracing::debug!(
        network = %network,
        rpc_url = %rpc_url,
        output = output.as_str(),
        offline = cli.offline,
        no_cache = cli.no_cache,
        "Resolved CLI configuration"
    );

    let mut network_config = NetworkConfig::for_network(network.clone());
    network_config.rpc_url = rpc_url.clone();
    network_config.no_cache = cli.no_cache;
    let save = cli.save.as_deref().and_then(|path| path.to_str());

    match &cli.command {
        Commands::Decode(args) => {
            let owned = commands::decode::DecodeArgs {
                tx_hash: args.tx_hash.clone(),
                raw: args.raw,
                short: args.short,
            };
            finish(
                commands::decode::run_with_options(
                    owned,
                    &network_config,
                    output.as_str(),
                    save,
                    cli.offline,
                )
                .await,
            )
        }
        Commands::Batch(args) => {
            let owned = commands::batch::BatchArgs {
                tx_hashes: args.tx_hashes.clone(),
                file: args.file.clone(),
            };
            finish(
                commands::batch::run_with_options(
                    owned,
                    &network_config,
                    output.as_str(),
                    save,
                    cli.offline,
                )
                .await,
            )
        }
        Commands::Replay(args) => finish(commands::replay::run(args, &network_config).await),
        Commands::Whatif(args) => finish(commands::whatif::run(args, &network_config).await),
        Commands::Export(args) => finish(commands::export::run(args, &network_config).await),
        Commands::Db(args) => match args.command {
            DbCommand::Update => run_db_update(&cli, output).await,
        },
        Commands::Trace(_) => emit_stub(&cli, "trace", output),
        Commands::Profile(_) => emit_stub(&cli, "profile", output),
        Commands::Inspect(_) => emit_stub(&cli, "inspect", output),
        Commands::Diff(_) => emit_stub(&cli, "diff", output),
        Commands::Serve(_) => emit_stub(&cli, "serve", output),
        Commands::Completions(_) => unreachable!("completions return before command dispatch"),
    }
}

fn finish(result: anyhow::Result<()>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::from(1)
        }
    }
}

fn init_tracing(cli: &Cli) {
    let level = if cli.quiet {
        "error"
    } else {
        match cli.verbose {
            0 => "warn",
            1 => "info",
            2 => "debug",
            _ => "trace",
        }
    };
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        tracing_subscriber::EnvFilter::new(format!("grat_core={level},prism={level}"))
    });
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(io::stderr)
        .with_ansi(!cli.no_color)
        .try_init();
}

fn run_completions(args: &CompletionsArgs) -> ExitCode {
    let mut command = Cli::command();
    generate(args.shell, &mut command, "prism", &mut io::stdout());
    ExitCode::SUCCESS
}

fn spawn_background_tasks(offline: bool) {
    tokio::spawn(async move {
        if let Err(error) = grat_core::taxonomy::updater::check_and_update(offline).await {
            tracing::debug!(%error, "Taxonomy update check failed");
        }
    });
    tokio::spawn(async move {
        let _ = version_check::check_for_updates(offline).await;
    });
}

fn emit(cli: &Cli, output: OutputFormat, emitted: &Emitted) -> ExitCode {
    let text = match output {
        OutputFormat::Json => emitted.json.as_str(),
        OutputFormat::Human | OutputFormat::Compact | OutputFormat::Short => emitted.text.as_str(),
    };
    println!("{text}");

    if let Some(path) = &cli.save {
        if let Err(error) = fs::write(path, &emitted.json) {
            eprintln!("error: failed to write '{}': {error}", path.display());
            return ExitCode::from(1);
        }
    }
    ExitCode::SUCCESS
}

fn emit_stub(cli: &Cli, command: &str, output: OutputFormat) -> ExitCode {
    let emitted = Emitted {
        text: format!("{command} is not yet implemented in this Prism CLI scaffold."),
        json: format!(r#"{{"command":"{command}","status":"not_implemented"}}"#),
    };
    emit(cli, output, &emitted)
}

async fn run_db_update(cli: &Cli, output: OutputFormat) -> ExitCode {
    if cli.offline {
        let emitted = Emitted {
            text: "Offline mode enabled: skipping taxonomy update.".to_string(),
            json: r#"{"command":"db update","status":"skipped","reason":"offline"}"#.to_string(),
        };
        return emit(cli, output, &emitted);
    }

    match grat_core::taxonomy::updater::check_and_update(false).await {
        Ok(()) => {
            let emitted = Emitted {
                text: "Taxonomy update check completed.".to_string(),
                json: r#"{"command":"db update","status":"ok"}"#.to_string(),
            };
            emit(cli, output, &emitted)
        }
        Err(error) => {
            eprintln!("error: taxonomy update failed: {error}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_global_flags_before_and_after_subcommand() {
        let cli = Cli::try_parse_from([
            "prism",
            "--output",
            "json",
            "-n",
            "mainnet",
            "--offline",
            "--no-cache",
            "--no-color",
            "-vv",
            "--config-path",
            "custom.toml",
            "decode",
            "abc123",
        ])
        .expect("CLI should parse");

        assert_eq!(cli.output, Some(OutputFormat::Json));
        assert_eq!(cli.network, Some(NetworkArg::Mainnet));
        assert!(cli.offline);
        assert!(cli.no_cache);
        assert!(cli.no_color);
        assert_eq!(cli.verbose, 2);
        assert_eq!(cli.config_path, Some(PathBuf::from("custom.toml")));

        let cli = Cli::try_parse_from(["prism", "trace", "abc123", "--output", "short", "-q"])
            .expect("global flags after subcommand should parse");
        assert_eq!(cli.output, Some(OutputFormat::Short));
        assert!(cli.quiet);
    }

    #[test]
    fn cli_validates_rpc_url_and_output() {
        assert!(Cli::try_parse_from([
            "prism",
            "--rpc-url",
            "https://rpc.example.com",
            "trace",
            "abc"
        ])
        .is_ok());
        assert!(Cli::try_parse_from(["prism", "--rpc-url", "not a url", "trace", "abc"]).is_err());
        assert!(
            Cli::try_parse_from(["prism", "--rpc-url", "ftp://example.com", "trace", "abc"])
                .is_err()
        );
        assert!(Cli::try_parse_from(["prism", "--output", "yaml", "trace", "abc"]).is_err());
    }

    #[test]
    fn cli_parses_all_subcommands() {
        for args in [
            vec!["prism", "decode", "hash"],
            vec!["prism", "decode", "--raw", "error text"],
            vec!["prism", "trace", "hash"],
            vec!["prism", "replay", "hash", "--interactive"],
            vec!["prism", "profile", "hash"],
            vec!["prism", "inspect", "hash"],
            vec!["prism", "diff", "hash", "--xdr"],
            vec!["prism", "whatif", "hash", "--modify", "patch.json"],
            vec![
                "prism", "export", "hash", "--format", "test", "--out", "tests",
            ],
            vec!["prism", "serve", "--port", "8080", "--host", "127.0.0.1"],
            vec!["prism", "db", "update"],
            vec!["prism", "completions", "bash"],
        ] {
            assert!(
                Cli::try_parse_from(&args).is_ok(),
                "failed to parse {args:?}"
            );
        }
    }

    #[test]
    fn output_format_round_trips() {
        for (text, expected) in [
            ("human", OutputFormat::Human),
            ("json", OutputFormat::Json),
            ("compact", OutputFormat::Compact),
            ("short", OutputFormat::Short),
        ] {
            assert_eq!(text.parse::<OutputFormat>().unwrap(), expected);
            assert_eq!(expected.as_str(), text);
        }
        assert!("yaml".parse::<OutputFormat>().is_err());
    }
}
