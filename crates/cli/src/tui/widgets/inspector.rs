use crate::tui::state::{AppState, FocusPanel};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Widget, Wrap};
use ratatui::Frame;

/// Inspector panel showing the selected invocation, its arguments, return
/// value, resources, and recorded ledger state.
pub struct Inspector<'a> {
    state: &'a AppState,
}

impl<'a> Inspector<'a> {
    pub fn new(state: &'a AppState) -> Self {
        Self { state }
    }
}

/// Renders the inspector directly into `area` of `frame`.
pub fn render(frame: &mut Frame, area: Rect, state: &AppState) {
    frame.render_widget(Inspector::new(state), area);
}

impl Widget for Inspector<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let focused = self.state.focus() == FocusPanel::Inspector;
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
            .title(Span::styled(" Inspector ", title_style));
        let inner = block.inner(area);
        block.render(area, buf);

        let Some(frame) = self.state.current_frame() else {
            let empty = Paragraph::new(Line::from(Span::styled(
                "No invocation selected",
                Style::default().fg(Color::DarkGray),
            )));
            empty.render(inner, buf);
            return;
        };

        let header_style = Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD);
        let label_style = Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD);
        let detail = self.state.current_detail();
        let pause = self.state.current_pause_state();

        let mut lines = vec![
            Line::from(Span::styled("Invocation", header_style)),
            Line::from(vec![
                Span::styled("  Contract: ", label_style),
                Span::raw(frame.contract_id.clone()),
            ]),
            Line::from(vec![
                Span::styled("  Function: ", label_style),
                Span::raw(frame.function_name.clone()),
            ]),
            Line::from(vec![
                Span::styled("  Depth: ", label_style),
                Span::raw(frame.depth.to_string()),
            ]),
            Line::from(vec![
                Span::styled("  CPU: ", label_style),
                Span::raw(format!(
                    "{} instructions (cumulative {})",
                    frame.cpu_instructions, frame.cumulative_cpu
                )),
            ]),
            Line::from(vec![
                Span::styled("  Memory: ", label_style),
                Span::raw(format!(
                    "{} bytes (cumulative {})",
                    frame.memory_bytes, frame.cumulative_memory
                )),
            ]),
            Line::from(""),
            Line::from(Span::styled("Arguments", header_style)),
        ];

        if frame.arguments.is_empty() {
            lines.push(Line::from(Span::styled(
                "  (none)",
                Style::default().fg(Color::DarkGray),
            )));
        } else {
            for argument in &frame.arguments {
                lines.push(Line::from(format!("  {argument}")));
            }
        }

        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("Return Value", header_style)));
        match detail.and_then(|detail| detail.return_value.as_deref()) {
            Some(value) => lines.push(Line::from(format!("  {value}"))),
            None => lines.push(Line::from(Span::styled(
                "  (none)",
                Style::default().fg(Color::DarkGray),
            ))),
        }

        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("Host Calls", header_style)));
        if let Some(detail) = detail {
            if detail.host_calls.is_empty() {
                lines.push(Line::from(Span::styled(
                    "  (none)",
                    Style::default().fg(Color::DarkGray),
                )));
            } else {
                for call in &detail.host_calls {
                    let mut text = if call.arguments.is_empty() {
                        call.function_name.clone()
                    } else {
                        format!("{}({})", call.function_name, call.arguments.join(", "))
                    };
                    if call.is_error {
                        text.push_str(" [error]");
                    }
                    if let Some(error) = &call.error {
                        text.push_str(&format!(": {error}"));
                    }
                    lines.push(Line::from(format!("  {text}")));
                }
            }
        }

        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("Authorization", header_style)));
        let auth_context = pause
            .map(|pause| pause.auth_context.as_slice())
            .unwrap_or(frame.auth_context.as_slice());
        if auth_context.is_empty() {
            lines.push(Line::from(Span::styled(
                "  (none)",
                Style::default().fg(Color::DarkGray),
            )));
        } else {
            for requirement in auth_context {
                lines.push(Line::from(format!("  {requirement}")));
            }
        }

        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("State Inspector", header_style)));
        if let Some(trace) = self.state.trace() {
            if trace.state_diff.entries.is_empty() {
                lines.push(Line::from(Span::styled(
                    "  (no state changes recorded)",
                    Style::default().fg(Color::DarkGray),
                )));
            } else {
                for entry in &trace.state_diff.entries {
                    let before = entry.before.as_deref().unwrap_or("<none>");
                    let after = entry.after.as_deref().unwrap_or("<none>");
                    lines.push(Line::from(format!(
                        "  {}: {} -> {} [{}]",
                        entry.key,
                        before,
                        after,
                        change_label(&entry.change_type)
                    )));
                }
            }
        }

        Paragraph::new(lines)
            .block(Block::default())
            .wrap(Wrap { trim: false })
            .render(inner, buf);
    }
}

fn change_label(change: &grat_core::types::trace::DiffChangeType) -> &'static str {
    use grat_core::types::trace::DiffChangeType;

    match change {
        DiffChangeType::Created => "created",
        DiffChangeType::Updated => "updated",
        DiffChangeType::Deleted => "deleted",
        DiffChangeType::Unchanged => "unchanged",
    }
}
