//! `grat replay` — reconstruct historical ledger state and replay a transaction
//! through grat-core's sandbox.
//!
//! Pass `--interactive` to hand control to the Ratatui TUI after the replay
//! completes; without it the trace is printed to stdout.

use anyhow::{Context, Result};
use clap::Args;
use colored::Colorize;
use grat_core::replay::replay_transaction;
use grat_core::types::config::NetworkConfig;
use grat_core::types::trace::ExecutionTrace;

/// Replay a historical Soroban transaction offline.
///
/// The command reconstructs the ledger state at the time the transaction ran,
/// then re-executes the host function through soroban-env-host in a local
/// sandbox. No funds are moved and no network state is modified.
#[derive(Debug, Args)]
pub struct ReplayArgs {
    /// Transaction hash to replay (64 hex characters).
    #[arg(value_name = "TX_HASH")]
    pub tx_hash: String,

    /// Network to fetch the transaction from.
    ///
    /// Accepts `mainnet`, `testnet`, `futurenet`, `local`, or a custom RPC URL.
    #[arg(long, short = 'n', default_value = "testnet", value_name = "NETWORK")]
    pub network: String,

    /// After replaying, open the interactive TUI debugger (requires a TTY).
    #[arg(long)]
    pub interactive: bool,

    /// Emit the full execution trace as JSON instead of the human-readable
    /// summary.
    #[arg(long)]
    pub json: bool,
}

pub async fn run(args: &ReplayArgs) -> Result<()> {
    let network = NetworkConfig::for_network(
        args.network
            .parse()
            .with_context(|| format!("invalid network {:?}", args.network))?,
    );

    let tx_hash = normalise_hash(&args.tx_hash)
        .with_context(|| format!("invalid transaction hash {:?}", args.tx_hash))?;

    eprintln!(
        "{} replaying {} on {}…",
        "→".cyan(),
        tx_hash.dimmed(),
        network.network
    );

    let trace = replay_transaction(&tx_hash, &network)
        .await
        .with_context(|| format!("failed to replay transaction {tx_hash}"))?;

    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&trace).context("failed to serialise trace")?
        );
        return Ok(());
    }

    print_trace_summary(&trace);

    if args.interactive {
        run_tui(&trace)?;
    }

    Ok(())
}

fn normalise_hash(hash: &str) -> Result<String> {
    let trimmed = hash.trim();
    anyhow::ensure!(
        trimmed.len() == 64 && trimmed.chars().all(|c| c.is_ascii_hexdigit()),
        "expected 64 hex characters, got {:?}",
        trimmed
    );
    Ok(trimmed.to_ascii_lowercase())
}

fn print_trace_summary(trace: &ExecutionTrace) {
    println!(
        "\n{} {}  ledger {}  network {}",
        "✔ Replay".green().bold(),
        trace.tx_hash.dimmed(),
        trace.ledger_sequence,
        trace.network
    );

    let profile = &trace.resource_profile;
    println!(
        "  CPU:    {} / {} instructions{}",
        profile.total_cpu,
        profile.cpu_limit,
        pct_str(profile.total_cpu, profile.cpu_limit)
    );
    println!(
        "  Memory: {} / {} bytes{}",
        profile.total_memory,
        profile.memory_limit,
        pct_str(profile.total_memory, profile.memory_limit)
    );

    let changed: Vec<_> = trace
        .state_diff
        .entries
        .iter()
        .filter(|e| {
            !matches!(
                e.change_type,
                grat_core::types::trace::DiffChangeType::Unchanged
            )
        })
        .collect();
    if changed.is_empty() {
        println!("  State:  no ledger entries changed");
    } else {
        println!(
            "  State:  {} ledger entr{} changed",
            changed.len(),
            if changed.len() == 1 { "y" } else { "ies" }
        );
    }

    if !trace.invocations.is_empty() {
        println!(
            "  Root invocation: {}::{}",
            trace.invocations[0].contract_id, trace.invocations[0].function_name
        );
    }

    if !trace.resource_profile.warnings.is_empty() {
        for w in &trace.resource_profile.warnings {
            println!("  {} {}", "⚠".yellow(), w);
        }
    }
}

/// Minimal Ratatui TUI: display the trace in a scrollable JSON view.
///
/// When stdin is not a TTY (e.g. in a CI pipe), prints a notice instead of
/// attempting to draw a terminal UI.
fn run_tui(trace: &ExecutionTrace) -> Result<()> {
    use std::io::IsTerminal;

    if !std::io::stdin().is_terminal() {
        eprintln!(
            "{} --interactive requires a TTY; skipping TUI",
            "⚠".yellow()
        );
        return Ok(());
    }

    // Ratatui TUI: render a scrollable JSON view of the execution trace.
    use crossterm::{
        event::{self, Event, KeyCode, KeyModifiers},
        execute,
        terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
    };
    use ratatui::{
        backend::CrosstermBackend,
        layout::{Constraint, Direction, Layout},
        style::{Color, Style},
        text::{Line, Span},
        widgets::{Block, Borders, Paragraph, Wrap},
        Terminal,
    };

    let json = serde_json::to_string_pretty(trace).context("failed to serialise trace for TUI")?;
    let lines: Vec<Line<'_>> = json
        .lines()
        .map(|l| Line::from(Span::raw(l.to_owned())))
        .collect();
    let total_lines = lines.len();

    enable_raw_mode().context("could not enable raw mode")?;
    let mut stdout = std::io::stdout();
    execute!(stdout, EnterAlternateScreen).context("could not enter alternate screen")?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).context("could not create terminal")?;

    let mut scroll: u16 = 0;

    loop {
        terminal.draw(|frame| {
            let area = frame.area();
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(1), Constraint::Length(1)])
                .split(area);

            let paragraph = Paragraph::new(lines.clone())
                .block(
                    Block::default()
                        .title(format!(
                            " grat replay — {} | ↑↓ scroll | q quit ",
                            &trace.tx_hash[..16]
                        ))
                        .borders(Borders::ALL),
                )
                .wrap(Wrap { trim: false })
                .scroll((scroll, 0));
            frame.render_widget(paragraph, chunks[0]);

            let status = Line::from(vec![Span::styled(
                format!(
                    " line {}/{total_lines}  network: {}  ledger: {}",
                    scroll.saturating_add(1),
                    trace.network,
                    trace.ledger_sequence
                ),
                Style::default().fg(Color::DarkGray),
            )]);
            let status_bar = Paragraph::new(status).style(Style::default().bg(Color::DarkGray));
            frame.render_widget(status_bar, chunks[1]);
        })?;

        if event::poll(std::time::Duration::from_millis(200))? {
            if let Event::Key(key) = event::read()? {
                match (key.code, key.modifiers) {
                    (KeyCode::Char('q'), _) | (KeyCode::Char('c'), KeyModifiers::CONTROL) => break,
                    (KeyCode::Down, _) | (KeyCode::Char('j'), _) => {
                        scroll = scroll.saturating_add(1).min(total_lines as u16);
                    }
                    (KeyCode::Up, _) | (KeyCode::Char('k'), _) => {
                        scroll = scroll.saturating_sub(1);
                    }
                    (KeyCode::PageDown, _) => {
                        scroll = scroll.saturating_add(20).min(total_lines as u16);
                    }
                    (KeyCode::PageUp, _) => {
                        scroll = scroll.saturating_sub(20);
                    }
                    _ => {}
                }
            }
        }
    }

    disable_raw_mode().context("could not disable raw mode")?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)
        .context("could not leave alternate screen")?;

    Ok(())
}

fn pct_str(used: u64, limit: u64) -> String {
    if limit == 0 {
        return String::new();
    }
    format!(" ({:.1}%)", used as f64 / limit as f64 * 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalise_accepts_valid_hash() {
        let h = "AB".repeat(32);
        assert_eq!(normalise_hash(&h).unwrap(), "ab".repeat(32));
    }

    #[test]
    fn normalise_rejects_short_hash() {
        assert!(normalise_hash("abc").is_err());
    }

    #[test]
    fn normalise_rejects_non_hex() {
        assert!(normalise_hash(&"zz".repeat(32)).is_err());
    }
}
