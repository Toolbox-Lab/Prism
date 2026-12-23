pub mod app;
pub mod state;
pub mod widgets;

pub use app::{App, TuiApp};
pub use state::{
    AppState, FocusPanel, InvocationDetail, Panel, ReplayState, TuiPanel, TuiState,
};
pub use widgets::{Controls, Inspector, Timeline};

use grat_core::types::trace::ExecutionTrace;
use std::io;

/// Launches the interactive replay TUI for an already reconstructed trace.
pub fn run(trace: ExecutionTrace) -> io::Result<()> {
    TuiApp::new(trace).run()
}

/// Alias for [`run`].
pub fn run_interactive(trace: ExecutionTrace) -> io::Result<()> {
    run(trace)
}
