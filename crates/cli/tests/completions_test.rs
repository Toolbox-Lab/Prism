//! Tests for `grat completions` (issue #570).

use clap_complete::Shell;
use grat_cli::commands::completions::generate;

const SUPPORTED_SHELLS: [Shell; 5] = [
    Shell::Bash,
    Shell::Zsh,
    Shell::Fish,
    Shell::PowerShell,
    Shell::Elvish,
];

#[test]
fn generates_completions_for_every_supported_shell() {
    for shell in SUPPORTED_SHELLS {
        let shell_name = shell.to_string();
        let script = String::from_utf8(generate(shell))
            .unwrap_or_else(|error| panic!("{shell_name} completions are not UTF-8: {error}"));

        assert!(
            !script.trim().is_empty(),
            "{shell_name} completions should not be empty"
        );
        assert!(
            script.contains("grat"),
            "{shell_name} completions should register the `grat` binary"
        );
    }
}

#[test]
fn completions_cover_the_subcommands() {
    let script = String::from_utf8(generate(Shell::Bash)).unwrap();

    for subcommand in [
        "serve",
        "search-error",
        "db",
        "auth",
        "diagnostic",
        "history",
        "clean",
        "completions",
    ] {
        assert!(
            script.contains(subcommand),
            "bash completions should mention `{subcommand}`"
        );
    }
}
