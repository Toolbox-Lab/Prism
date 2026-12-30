use std::sync::atomic::{AtomicBool, Ordering};

use owo_colors::{OwoColorize, Style};

static COLOR_ENABLED: AtomicBool = AtomicBool::new(true);

pub fn set_color_enabled(enabled: bool) {
    COLOR_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn colors_enabled() -> bool {
    COLOR_ENABLED.load(Ordering::Relaxed)
}

/// Decide whether colored output should be used. `--no-color` and the
/// `NO_COLOR` environment variable (https://no-color.org) both disable it.
pub fn resolve_color_enabled(no_color_flag: bool) -> bool {
    color_enabled_for(no_color_flag, std::env::var_os("NO_COLOR").as_deref())
}

fn color_enabled_for(no_color_flag: bool, no_color_env: Option<&std::ffi::OsStr>) -> bool {
    if no_color_flag {
        return false;
    }
    !matches!(no_color_env, Some(v) if !v.is_empty())
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::{colors_enabled, set_color_enabled};
    use std::cell::Cell;
    use std::sync::{Mutex, MutexGuard};

    static COLOR_FLAG_LOCK: Mutex<()> = Mutex::new(());
    thread_local! {
        static HOLDS_COLOR_LOCK: Cell<bool> = const { Cell::new(false) };
    }

    /// Serializes tests that read or change the process-wide color flag and
    /// restores the previous value on drop. Nested guards on the same thread
    /// reuse the already-held lock.
    pub(crate) struct ColorFlagGuard {
        previous: bool,
        lock: Option<MutexGuard<'static, ()>>,
        owns_lock: bool,
    }

    impl ColorFlagGuard {
        pub(crate) fn set(enabled: bool) -> Self {
            let already_held = HOLDS_COLOR_LOCK.with(Cell::get);
            let lock = if already_held {
                None
            } else {
                let guard = COLOR_FLAG_LOCK
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                HOLDS_COLOR_LOCK.with(|held| held.set(true));
                Some(guard)
            };
            let previous = colors_enabled();
            set_color_enabled(enabled);
            Self {
                previous,
                lock,
                owns_lock: !already_held,
            }
        }
    }

    impl Drop for ColorFlagGuard {
        fn drop(&mut self) {
            set_color_enabled(self.previous);
            if self.owns_lock {
                HOLDS_COLOR_LOCK.with(|held| held.set(false));
            }
            self.lock.take();
        }
    }
}

#[derive(Clone, Copy)]
pub struct ColorPalette {
    pub error: Style,
    pub warning: Style,
    pub success: Style,
    pub metadata: Style,
    pub muted: Style,
    pub accent: Style,
}

impl Default for ColorPalette {
    fn default() -> Self {
        Self {
            error: Style::new().red().bold(),
            warning: Style::new().yellow().bold(),
            success: Style::new().green().bold(),
            metadata: Style::new().cyan(),
            muted: Style::new().dimmed(),
            accent: Style::new().white().bold(),
        }
    }
}

impl ColorPalette {
    fn paint(text: &str, style: Style) -> String {
        if colors_enabled() {
            format!("{}", text.style(style))
        } else {
            text.to_string()
        }
    }

    pub fn error_text(&self, text: &str) -> String {
        Self::paint(text, self.error)
    }

    pub fn warning_text(&self, text: &str) -> String {
        Self::paint(text, self.warning)
    }

    pub fn success_text(&self, text: &str) -> String {
        Self::paint(text, self.success)
    }

    pub fn metadata_text(&self, text: &str) -> String {
        Self::paint(text, self.metadata)
    }

    pub fn muted_text(&self, text: &str) -> String {
        Self::paint(text, self.muted)
    }

    pub fn accent_text(&self, text: &str) -> String {
        Self::paint(text, self.accent)
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::ColorFlagGuard;
    use super::*;

    fn palette() -> ColorPalette {
        ColorPalette::default()
    }

    #[test]
    fn disabled_colors_return_raw_text_from_every_helper() {
        let _guard = ColorFlagGuard::set(false);
        let palette = palette();

        assert_eq!(palette.error_text("plain text"), "plain text");
        assert_eq!(palette.warning_text("plain text"), "plain text");
        assert_eq!(palette.success_text("plain text"), "plain text");
        assert_eq!(palette.metadata_text("plain text"), "plain text");
        assert_eq!(palette.muted_text("plain text"), "plain text");
        assert_eq!(palette.accent_text("plain text"), "plain text");
    }

    #[test]
    fn disabled_colors_never_emit_esc_sequences() {
        let _guard = ColorFlagGuard::set(false);
        let palette = palette();

        let inputs = ["", "boom", "multi\nline", "unicode ✓ ✗ — é"];

        for input in inputs {
            for out in [
                palette.error_text(input),
                palette.warning_text(input),
                palette.success_text(input),
                palette.metadata_text(input),
                palette.muted_text(input),
                palette.accent_text(input),
            ] {
                assert_eq!(out, input, "expected raw text for {input:?}, got {out:?}");
                assert!(
                    !out.contains('\u{1b}'),
                    "ESC sequence leaked for {input:?}: {out:?}"
                );
            }
        }
    }

    #[test]
    fn enabled_colors_restore_ansi_output_for_every_helper() {
        let _guard = ColorFlagGuard::set(true);
        let palette = palette();

        for text in ["boom", "warn", "ok"] {
            for out in [
                palette.error_text(text),
                palette.warning_text(text),
                palette.success_text(text),
                palette.metadata_text(text),
                palette.muted_text(text),
                palette.accent_text(text),
            ] {
                assert!(
                    out.contains('\u{1b}'),
                    "expected ANSI escapes with colors enabled for {text:?}: {out:?}"
                );
                assert!(
                    out.contains(text),
                    "styled output lost the original text {text:?}: {out:?}"
                );
            }
        }
    }

    #[test]
    fn toggling_colors_round_trips_between_raw_and_styled_output() {
        let _outer = ColorFlagGuard::set(true);
        let palette = palette();
        assert!(colors_enabled(), "outer guard should have enabled colors");

        {
            let _inner = ColorFlagGuard::set(false);
            assert!(!colors_enabled());
            assert_eq!(palette.error_text("raw"), "raw");
        }

        // The inner guard restored the flag value captured when it was
        // created, so styled output must work again without manual cleanup.
        assert!(colors_enabled(), "flag was not restored after inner guard");
        assert!(
            palette.error_text("raw").contains('\u{1b}'),
            "styled output not restored after re-enabling colors"
        );
    }

    #[test]
    fn guard_restores_previous_flag_value_even_when_it_was_disabled() {
        let _outer = ColorFlagGuard::set(false);

        {
            let _inner = ColorFlagGuard::set(true);
            assert!(colors_enabled());
            assert!(palette().error_text("raw").contains('\u{1b}'));
        }

        assert!(
            !colors_enabled(),
            "inner guard should have restored the disabled state"
        );
    }

    #[test]
    fn color_resolution_honors_flag_and_no_color_env() {
        use std::ffi::OsStr;
        assert!(color_enabled_for(false, None));
        assert!(color_enabled_for(false, Some(OsStr::new(""))));
        assert!(!color_enabled_for(true, None));
        assert!(!color_enabled_for(false, Some(OsStr::new("1"))));
    }
}
