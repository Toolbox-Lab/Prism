use crate::tui::state::{AppState, FocusPanel};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Widget};
use ratatui::Frame;

/// Timeline panel listing recorded invocations and the current selection.
pub struct Timeline<'a> {
    state: &'a AppState,
}

impl<'a> Timeline<'a> {
    pub fn new(state: &'a AppState) -> Self {
        Self { state }
    }
}

/// Renders the timeline directly into `area` of `frame`.
pub fn render(frame: &mut Frame, area: Rect, state: &AppState) {
    frame.render_widget(Timeline::new(state), area);
}

impl Widget for Timeline<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let focused = self.state.focus() == FocusPanel::Timeline;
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
            .title(Span::styled(" Timeline ", title_style));
        let inner = block.inner(area);
        block.render(area, buf);

        let frames = self.state.frames();
        if frames.is_empty() {
            let empty = Paragraph::new(Line::from(Span::styled(
                "No invocations recorded",
                Style::default().fg(Color::DarkGray),
            )));
            empty.render(inner, buf);
            return;
        }

        let selected = self.state.current_index().unwrap_or(0);
        let height = inner.height as usize;
        let visible = height.max(1);
        let half = visible / 2;
        let max_start = frames.len().saturating_sub(visible);
        let start = selected.saturating_sub(half).min(max_start);

        let mut lines = Vec::new();
        for (index, frame) in frames.iter().enumerate().skip(start).take(visible) {
            let detail = self.state.details().get(index);
            let mut spans = vec![
                Span::raw("  ".repeat(frame.depth)),
                Span::styled("▸ ", Style::default().fg(Color::DarkGray)),
                Span::styled(
                    frame.contract_id.clone(),
                    Style::default().fg(Color::Yellow),
                ),
                Span::raw("::"),
                Span::styled(
                    frame.function_name.clone(),
                    Style::default().fg(Color::White),
                ),
            ];

            if detail.is_some_and(|detail| detail.is_error) {
                spans.push(Span::styled(
                    " [error]",
                    Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                ));
            }

            let mut line = Line::from(spans);
            if index == selected {
                line = line.style(
                    Style::default()
                        .bg(Color::DarkGray)
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                );
            }
            lines.push(line);
        }

        Paragraph::new(lines).render(inner, buf);
    }
}
