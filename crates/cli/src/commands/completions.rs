//! `grat completions <shell>` - shell completion script generation.

use clap_complete::Shell;

use super::Cli;

#[derive(clap::Args, Debug)]
pub struct CompletionsArgs {
    /// Shell to generate completions for
    #[arg(value_enum)]
    pub shell: Shell,
}

/// Render the completion script for `shell` as bytes.
///
/// Uses the full command tree, so every subcommand and flag is completed.
pub fn generate(shell: Shell) -> Vec<u8> {
    let mut command = <Cli as clap::CommandFactory>::command();
    let mut output = Vec::new();
    clap_complete::generate(shell, &mut command, "grat", &mut output);
    output
}

pub fn run(args: &CompletionsArgs) -> anyhow::Result<()> {
    use std::io::Write;

    let script = generate(args.shell);
    std::io::stdout().write_all(&script)?;
    Ok(())
}
