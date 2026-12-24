use crate::tui::state::AppState;
use crate::tui::widgets::{Controls, Inspector, Timeline};
use crossterm::cursor;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use grat_core::types::trace::ExecutionTrace;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::Terminal;
use std::io::{self, Stdout};
use std::time::Duration;

const POLL_TIMEOUT: Duration = Duration::from_millis(250);

/// Interactive replay application that owns TUI state and terminal lifecycle.
pub struct TuiApp {
    state: AppState,
}

impl TuiApp {
    /// Creates an interactive replay app for a reconstructed execution trace.
    pub fn new(trace: ExecutionTrace) -> Self {
        Self {
            state: AppState::new(trace),
        }
    }

    /// Creates an app from an existing state.
    pub fn with_state(state: AppState) -> Self {
        Self { state }
    }

    /// Read-only access to TUI state.
    pub fn state(&self) -> &AppState {
        &self.state
    }

    /// Mutable access to TUI state.
    pub fn state_mut(&mut self) -> &mut AppState {
        &mut self.state
    }

    /// Runs the interactive TUI until the user quits.
    ///
    /// Terminal setup happens inside this method, after replay reconstruction
    /// has already completed. Raw mode, the alternate screen, and cursor
    /// visibility are restored on every exit path.
    pub fn run(mut self) -> io::Result<()> {
        let mut guard = TerminalGuard::new()?;

        loop {
            guard.terminal.draw(|frame| self.draw(frame))?;

            if event::poll(POLL_TIMEOUT)? {
                let event = event::read()?;
                if !self.handle_event(event) {
                    break;
                }
            }

            if self.state.should_quit() {
                break;
            }
        }

        Ok(())
    }

    /// Renders the current state into a ratatui frame.
    pub fn draw(&self, frame: &mut ratatui::Frame) {
        let area = frame.area();
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(3), Constraint::Length(4)])
            .split(area);
        let main = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(38), Constraint::Percentage(62)])
            .split(chunks[0]);

        frame.render_widget(Timeline::new(&self.state), main[0]);
        frame.render_widget(Inspector::new(&self.state), main[1]);
        frame.render_widget(Controls::new(&self.state), chunks[1]);
    }

    /// Handles a crossterm event; returns `false` when the event loop should
    /// stop.
    pub fn handle_event(&mut self, event: Event) -> bool {
        match event {
            Event::Key(key) if key.kind == KeyEventKind::Press => self.handle_key(key),
            Event::Resize(_, _) => true,
            _ => true,
        }
    }

    /// Handles a key press; returns `false` when the app should quit.
    pub fn handle_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);

        match key.code {
            KeyCode::Char('c') if ctrl => {
                self.state.quit();
                false
            }
            KeyCode::Char('q') | KeyCode::Esc => {
                self.state.quit();
                false
            }
            KeyCode::Tab if shift => {
                self.state.focus_previous();
                true
            }
            KeyCode::Tab => {
                self.state.focus_next();
                true
            }
            KeyCode::BackTab => {
                self.state.focus_previous();
                true
            }
            KeyCode::Char('j') | KeyCode::Down => {
                self.state.select_next();
                true
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.state.select_previous();
                true
            }
            KeyCode::Char('s') => {
                self.state.step_into();
                true
            }
            KeyCode::Char('o') => {
                self.state.step_over();
                true
            }
            KeyCode::Home => {
                self.state.seek(0);
                true
            }
            KeyCode::End => {
                if let Some(last) = self.state.frame_count().checked_sub(1) {
                    self.state.seek(last);
                }
                true
            }
            KeyCode::PageDown => {
                let total = self.state.frame_count();
                if total > 0 {
                    let next = self
                        .state
                        .current_index()
                        .map_or(0, |index| (index + 10).min(total - 1));
                    self.state.seek(next);
                }
                true
            }
            KeyCode::PageUp => {
                let previous = self
                    .state
                    .current_index()
                    .map_or(0, |index| index.saturating_sub(10));
                self.state.seek(previous);
                true
            }
            _ => true,
        }
    }
}

/// Alias for [`TuiApp`].
pub type App = TuiApp;

struct TerminalGuard {
    terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TerminalGuard {
    fn new() -> io::Result<Self> {
        enable_raw_mode()?;

        let mut stdout = io::stdout();
        if let Err(error) = execute!(stdout, EnterAlternateScreen, cursor::Hide) {
            let _ = execute!(stdout, LeaveAlternateScreen, cursor::Show);
            let _ = disable_raw_mode();
            return Err(error);
        }

        let backend = CrosstermBackend::new(stdout);
        match Terminal::new(backend) {
            Ok(mut terminal) => {
                if let Err(error) = terminal.clear() {
                    let _ = disable_raw_mode();
                    let _ = execute!(
                        terminal.backend_mut(),
                        LeaveAlternateScreen,
                        cursor::Show
                    );
                    let _ = terminal.show_cursor();
                    return Err(error);
                }
                Ok(Self { terminal })
            }
            Err(error) => {
                let _ = execute!(io::stdout(), LeaveAlternateScreen, cursor::Show);
                let _ = disable_raw_mode();
                Err(error)
            }
        }
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(
            self.terminal.backend_mut(),
            LeaveAlternateScreen,
            cursor::Show
        );
        let _ = self.terminal.show_cursor();
    }
}

impl std::ops::Deref for TerminalGuard {
    type Target = Terminal<CrosstermBackend<Stdout>>;

    fn deref(&self) -> &Self::Target {
        &self.terminal
    }
}

impl std::ops::DerefMut for TerminalGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.terminal
    }
}
