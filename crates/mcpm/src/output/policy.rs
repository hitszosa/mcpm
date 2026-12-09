//! Orthogonal terminal capability policies evaluated from a single process/terminal snapshot.
//!
//! Keeps Console layout (`Interactive` vs `Plain`), ANSI color, Policy B progress indicators,
//! interactive prompts/selectors, and OSC probing independent from each other.

use crate::terminal;

use super::mode::{self, OutputFormat};

/// Layout variant for [`OutputFormat::Console`] (inspired by Linux `ls`).
///
/// ONLY `crate::output::*` Console renderers may inspect this to adapt layout between
/// interactive terminals and non-TTY pipes / AI Agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConsoleMode {
    Interactive,
    Plain,
}

/// Pure snapshot of resolved output state and hardware terminal flags used to evaluate every
/// orthogonal capability policy consistently.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PolicyContext {
    pub(crate) effective: OutputFormat,
    pub(crate) requested: Option<OutputFormat>,
    pub(crate) json_mode: bool,
    pub(crate) stdin_is_tty: bool,
    pub(crate) stdout_is_tty: bool,
    pub(crate) stderr_is_tty: bool,
    pub(crate) is_dumb: bool,
    pub(crate) no_color: bool,
}

impl PolicyContext {
    /// Captures the live process output state and hardware terminal capabilities.
    pub(crate) fn current() -> Self {
        let state = mode::snapshot();
        Self {
            effective: state.effective_or_fallback(),
            requested: state.requested,
            json_mode: state.is_json_mode(),
            stdin_is_tty: terminal::stdin_is_terminal(),
            stdout_is_tty: terminal::stdout_is_terminal(),
            stderr_is_tty: terminal::stderr_is_terminal(),
            is_dumb: terminal::is_dumb(),
            no_color: std::env::var_os("NO_COLOR").is_some(),
        }
    }

    pub(crate) const fn console_mode(&self) -> ConsoleMode {
        stream_console_mode(self.stdout_is_tty, self.is_dumb)
    }

    pub(crate) const fn stderr_console_mode(&self) -> ConsoleMode {
        stream_console_mode(self.stderr_is_tty, self.is_dumb)
    }

    pub(crate) const fn early_clap_color(&self) -> clap::ColorChoice {
        if !matches!(self.requested, Some(OutputFormat::Tsv | OutputFormat::Json))
            && !self.no_color
            && !self.is_dumb
        {
            clap::ColorChoice::Auto
        } else {
            clap::ColorChoice::Never
        }
    }

    pub(crate) const fn stdout_color_enabled(&self) -> bool {
        matches!(self.effective, OutputFormat::Console)
            && self.stdout_is_tty
            && !self.is_dumb
            && !self.no_color
    }

    pub(crate) const fn stderr_color_enabled(&self) -> bool {
        !self.json_mode && self.stderr_is_tty && !self.is_dumb && !self.no_color
    }

    /// Policy B: stderr progress bars draw for Console and implicit redirected TSV, never for
    /// explicit `--tsv`, JSON, TUI, redirected stderr, or `TERM=dumb`.
    pub(crate) const fn progress_enabled(&self) -> bool {
        let format_allows = match self.effective {
            OutputFormat::Console => true,
            OutputFormat::Tsv => self.requested.is_none(),
            OutputFormat::Tui | OutputFormat::Json => false,
        };
        format_allows && self.stderr_is_tty && !self.is_dumb
    }

    pub(crate) const fn prompts_enabled(&self) -> bool {
        matches!(self.effective, OutputFormat::Console)
            && !matches!(self.requested, Some(OutputFormat::Tsv | OutputFormat::Json))
            && self.stdin_is_tty
            && self.stdout_is_tty
            && self.stderr_is_tty
    }

    pub(crate) const fn selector_enabled(&self) -> bool {
        self.prompts_enabled() && !self.is_dumb
    }

    pub(crate) const fn color_probe_allowed(&self) -> bool {
        !matches!(self.effective, OutputFormat::Tsv | OutputFormat::Json)
            && !matches!(self.requested, Some(OutputFormat::Tsv | OutputFormat::Json))
            && !self.no_color
            && !self.is_dumb
            && (self.stdout_is_tty || self.stderr_is_tty)
    }
}

const fn stream_console_mode(is_tty: bool, is_dumb: bool) -> ConsoleMode {
    if is_tty && !is_dumb {
        ConsoleMode::Interactive
    } else {
        ConsoleMode::Plain
    }
}

pub(crate) fn console_mode() -> ConsoleMode {
    PolicyContext::current().console_mode()
}

pub(crate) fn stderr_console_mode() -> ConsoleMode {
    PolicyContext::current().stderr_console_mode()
}

pub(crate) fn early_clap_color() -> clap::ColorChoice {
    PolicyContext::current().early_clap_color()
}

pub(crate) fn stdout_color_enabled() -> bool {
    PolicyContext::current().stdout_color_enabled()
}

pub(crate) fn stderr_color_enabled() -> bool {
    PolicyContext::current().stderr_color_enabled()
}

pub(crate) fn progress_enabled() -> bool {
    PolicyContext::current().progress_enabled()
}

pub(crate) fn prompts_enabled() -> bool {
    PolicyContext::current().prompts_enabled()
}

pub(crate) fn selector_enabled() -> bool {
    PolicyContext::current().selector_enabled()
}

pub(crate) fn color_probe_allowed() -> bool {
    PolicyContext::current().color_probe_allowed()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tty_console() -> PolicyContext {
        PolicyContext {
            effective: OutputFormat::Console,
            requested: None,
            json_mode: false,
            stdin_is_tty: true,
            stdout_is_tty: true,
            stderr_is_tty: true,
            is_dumb: false,
            no_color: false,
        }
    }

    #[test]
    fn policy_b_progress_and_orthogonal_capabilities_truth_table() {
        // Policy B progress matrix.
        for (effective, requested, stderr_is_tty, is_dumb, expected) in [
            (OutputFormat::Console, None, true, false, true),
            (OutputFormat::Console, Some(OutputFormat::Console), true, false, true),
            (OutputFormat::Tsv, None, true, false, true),
            (OutputFormat::Tsv, Some(OutputFormat::Tsv), true, false, false),
            (OutputFormat::Json, None, true, false, false),
            (OutputFormat::Json, Some(OutputFormat::Json), true, false, false),
            (OutputFormat::Tui, None, true, false, false),
            (OutputFormat::Console, None, false, false, false),
            (OutputFormat::Console, None, true, true, false),
        ] {
            let ctx = PolicyContext {
                effective,
                requested,
                json_mode: effective == OutputFormat::Json,
                stderr_is_tty,
                is_dumb,
                ..tty_console()
            };
            assert_eq!(ctx.progress_enabled(), expected);
        }

        // TERM=dumb forces Plain layout and disables colors, selectors, and OSC probes.
        let dumb = PolicyContext {
            is_dumb: true,
            ..tty_console()
        };
        assert_eq!(dumb.console_mode(), ConsoleMode::Plain);
        assert!(!dumb.stdout_color_enabled());
        assert!(!dumb.stderr_color_enabled());
        assert!(!dumb.selector_enabled());
        assert!(!dumb.color_probe_allowed());
        assert_eq!(dumb.early_clap_color(), clap::ColorChoice::Never);

        // Redirected stderr disables prompts, stderr color, and progress while keeping stdout Interactive.
        let no_stderr_tty = PolicyContext {
            stderr_is_tty: false,
            ..tty_console()
        };
        assert_eq!(no_stderr_tty.console_mode(), ConsoleMode::Interactive);
        assert_eq!(no_stderr_tty.stderr_console_mode(), ConsoleMode::Plain);
        assert!(!no_stderr_tty.prompts_enabled());
        assert!(!no_stderr_tty.stderr_color_enabled());
        assert!(!no_stderr_tty.progress_enabled());
    }
}
