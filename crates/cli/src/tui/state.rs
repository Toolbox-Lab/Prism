use grat_core::debugger::{ExecutionStepper, InvocationFrame, PauseState, StepCommand};
use grat_core::types::trace::{ContractInvocation, ExecutionTrace, HostFunctionCall};
use std::ops::{Deref, DerefMut};

/// Panel that currently owns keyboard focus in the TUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FocusPanel {
    #[default]
    Timeline,
    Inspector,
    Controls,
}

impl FocusPanel {
    /// Returns the next panel in Tab cycling order.
    pub fn next(self) -> Self {
        match self {
            Self::Timeline => Self::Inspector,
            Self::Inspector => Self::Controls,
            Self::Controls => Self::Timeline,
        }
    }

    /// Returns the previous panel in Shift+Tab cycling order.
    pub fn previous(self) -> Self {
        match self {
            Self::Timeline => Self::Controls,
            Self::Inspector => Self::Timeline,
            Self::Controls => Self::Inspector,
        }
    }
}

/// Alias for [`FocusPanel`] for callers that refer to panels generically.
pub type Panel = FocusPanel;

/// Alias for [`FocusPanel`] for callers that refer to panels generically.
pub type TuiPanel = FocusPanel;

/// Additional per-invocation data that is not part of [`InvocationFrame`].
#[derive(Debug, Clone, Default)]
pub struct InvocationDetail {
    pub return_value: Option<String>,
    pub is_error: bool,
    pub host_calls: Vec<HostFunctionCall>,
    pub child_count: usize,
}

/// Mutable state backing the interactive replay TUI.
pub struct AppState {
    stepper: ExecutionStepper,
    details: Vec<InvocationDetail>,
    focus: FocusPanel,
    should_quit: bool,
}

impl AppState {
    /// Creates state paused on the first recorded invocation of `trace`.
    pub fn new(trace: ExecutionTrace) -> Self {
        let mut details = Vec::new();
        flatten_details(&trace.invocations, &mut details);
        let stepper = ExecutionStepper::with_trace(trace);

        Self {
            stepper,
            details,
            focus: FocusPanel::Timeline,
            should_quit: false,
        }
    }

    /// The execution trace loaded into the TUI.
    pub fn trace(&self) -> Option<&ExecutionTrace> {
        self.stepper.trace()
    }

    /// The read-only execution stepper driving the current position.
    pub fn stepper(&self) -> &ExecutionStepper {
        &self.stepper
    }

    /// Mutable access to the execution stepper.
    ///
    /// Invocation metadata is refreshed when the returned guard is dropped, so
    /// replacing the trace keeps details synchronized.
    pub fn stepper_mut(&mut self) -> StepperMut<'_> {
        StepperMut {
            stepper: &mut self.stepper,
            details: &mut self.details,
        }
    }

    /// Flattened invocation frames in depth-first display order.
    pub fn frames(&self) -> &[InvocationFrame] {
        self.stepper.frames()
    }

    /// Total number of recorded invocation frames.
    pub fn frame_count(&self) -> usize {
        self.stepper.frames().len()
    }

    /// Index of the currently selected invocation, if any.
    pub fn current_index(&self) -> Option<usize> {
        self.stepper.current_index()
    }

    /// Frame currently selected in the timeline.
    pub fn current_frame(&self) -> Option<&InvocationFrame> {
        self.stepper.current_frame()
    }

    /// Extra metadata for the currently selected invocation.
    pub fn current_detail(&self) -> Option<&InvocationDetail> {
        self.current_index()
            .and_then(|index| self.details.get(index))
    }

    /// Paused state describing budget and storage at the selected frame.
    pub fn current_pause_state(&self) -> Option<&PauseState> {
        self.stepper.current_state()
    }

    /// All extra per-invocation metadata in depth-first order.
    pub fn details(&self) -> &[InvocationDetail] {
        &self.details
    }

    /// The panel that currently has focus.
    pub fn focus(&self) -> FocusPanel {
        self.focus
    }

    /// Sets focus to a specific panel.
    pub fn set_focus(&mut self, focus: FocusPanel) {
        self.focus = focus;
    }

    /// Cycles focus to the next panel.
    pub fn focus_next(&mut self) {
        self.focus = self.focus.next();
    }

    /// Cycles focus to the previous panel.
    pub fn focus_previous(&mut self) {
        self.focus = self.focus.previous();
    }

    /// Moves selection to the next invocation, clamped at the end.
    pub fn select_next(&mut self) {
        let total = self.frame_count();
        if total == 0 {
            return;
        }

        let next = self
            .current_index()
            .map_or(0, |index| (index + 1).min(total - 1));
        self.stepper.seek(next);
    }

    /// Moves selection to the previous invocation, clamped at the start.
    pub fn select_previous(&mut self) {
        if self.frame_count() == 0 {
            return;
        }

        let previous = self
            .current_index()
            .map_or(0, |index| index.saturating_sub(1));
        self.stepper.seek(previous);
    }

    /// Seeks directly to an invocation index, clamping to valid bounds.
    pub fn seek(&mut self, index: usize) -> Option<&PauseState> {
        self.stepper.seek(index)
    }

    /// Steps into the next recorded invocation.
    pub fn step_into(&mut self) -> Option<&PauseState> {
        self.stepper.step(StepCommand::StepInto)
    }

    /// Steps over nested invocations to the next sibling or ancestor.
    pub fn step_over(&mut self) -> Option<&PauseState> {
        self.stepper.step(StepCommand::StepOver)
    }

    /// Rewinds the replay to its first recorded invocation.
    pub fn reset(&mut self) {
        self.stepper.reset();
    }

    /// The current 1-based replay position and total frame count.
    ///
    /// Returns `(0, 0)` when the trace has no invocations.
    pub fn position(&self) -> (usize, usize) {
        let total = self.frame_count();
        self.current_index()
            .filter(|_| total > 0)
            .map_or((0, total), |index| (index + 1, total))
    }

    /// Requests that the TUI exit its event loop.
    pub fn quit(&mut self) {
        self.should_quit = true;
    }

    /// Whether the TUI has been asked to quit.
    pub fn should_quit(&self) -> bool {
        self.should_quit
    }
}

/// Guard providing mutable access to the execution stepper while keeping
/// invocation metadata synchronized.
pub struct StepperMut<'a> {
    stepper: &'a mut ExecutionStepper,
    details: &'a mut Vec<InvocationDetail>,
}

impl<'a> Deref for StepperMut<'a> {
    type Target = ExecutionStepper;

    fn deref(&self) -> &Self::Target {
        &*self.stepper
    }
}

impl<'a> DerefMut for StepperMut<'a> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut *self.stepper
    }
}

impl Drop for StepperMut<'_> {
    fn drop(&mut self) {
        self.details.clear();
        if let Some(trace) = self.stepper.trace() {
            flatten_details(&trace.invocations, &mut *self.details);
        }
    }
}

/// Alias for [`AppState`] describing the replay TUI state.
pub type TuiState = AppState;

/// Alias for [`AppState`] describing the replay TUI state.
pub type ReplayState = AppState;

fn flatten_details(invocations: &[ContractInvocation], out: &mut Vec<InvocationDetail>) {
    for invocation in invocations {
        out.push(InvocationDetail {
            return_value: invocation.return_value.clone(),
            is_error: invocation.is_error,
            host_calls: invocation.host_calls.clone(),
            child_count: invocation.sub_invocations.len(),
        });
        flatten_details(&invocation.sub_invocations, out);
    }
}
