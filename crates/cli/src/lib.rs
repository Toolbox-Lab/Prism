//! Library surface of the `grat` CLI.
//!
//! The binary in `src/main.rs` is a thin wrapper around [`commands::run`]; the
//! command implementations live here so integration tests in `tests/` can
//! exercise them without spawning a process.

pub mod commands;

pub use commands::{run, Cli, Commands};
