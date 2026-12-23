use crate::tui::state::{AppState, FocusPanel};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Widget, Wrap};
use ratatui::Frame;

const KEYBINDINGS: &str =
    "j/k ↑/↓ Navigate  Tab/Shift+Tab Focus  s Step Into  o Step Over  q/Esc/Ctrl+C Quit";

/// Controls panel containing keybinding hints and the replay status footer.
pub struct Controls<'a> {
    state: &'a AppState,
}

impl<'a> Controls<'a> {
    pub fn new(state: &'a AppState) -> Self {
        Self { state }
    }

    /// Formats a resource usage metric, rendering the limit as `n/a` when the
    /// replay profile did not supply one (a zero limit).
    pub fn format_usage(label: &str, used: u64, limit: u64) -> String {
        if limit == 0 {
            format!("{label}: {used} / n/a")
        } else {
            let percent = used as f64 * 100.0 / limit as f64;
            format!("{label}: {used} / {limit} ({percent:.1}%)")
        }
    }

    /// The footer status line with replay position and resource totals.
    pub fn footer_text(state: &AppState) -> String {
        let (current, total) = state.position();
        let (cpu, cpu_limit, memory, memory_limit) = state.trace().map_or(
            (0, 0, 0, 0),
            |trace| {
                let profile = &trace.resource_profile;
                (
                    profile.total_cpu,
                    profile.cpu_limit,
                    profile.total_memory,
                    profile.memory_limit,
                )
            },
        );

        format!(
            "Replay position: {current}/{total}  |  {}  |  {}",
            Self::format_usage("CPU instructions", cpu, cpu_limit),
            Self::format_usage("Memory bytes", memory, memory_limit),
        )
    }
}

/// Renders the controls panel directly into `area` of `frame`.
pub fn render(frame: &mut Frame, area: Rect, state: &AppState) {
    frame.render_widget(Controls::new(state), area);
}

/// Returns the static keybinding hint text.
pub fn keybindings() -> &'static str {
    KEYBINDINGS
}

/// Formats a resource usage metric, rendering `n/a` for an absent limit.
pub fn format_usage(label: &str, used: u64, limit: u64) -> String {
    Controls::format_usage(label, used, limit)
}

/// Builds the footer status line for `state`.
pub fn footer_text(state: &AppState) -> String {
    Controls::footer_text(state)
}

impl Widget for Controls<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let focused = self.state.focus() == FocusPanel::Controls;
        let border_style = if focused {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        let title_style = if focused {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().add_modifier(Modifier::BOLD)
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(border_style)
            .title(Span::styled(" Controls ", title_style));

        let hints = Line::from(Span::styled(
            KEYBINDINGS,
            Style::default().fg(Color::DarkGray),
        ));
        let footer = Line::from(Span::styled(
            Self::footer_text(self.state),
            Style::default().fg(Color::White),
        ));

        Paragraph::new(vec![hints, footer])
            .block(block)
            .wrap(Wrap { trim: true })
            .render(area, buf);
    }
}
