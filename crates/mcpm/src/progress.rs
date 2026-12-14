//! Shared terminal progress and coordinated diagnostics with caller-owned task labels.

use std::time::Duration;

use indicatif::{MultiProgress, ProgressBar, ProgressDrawTarget, ProgressStyle};

#[derive(Debug)]
pub(crate) struct Progress {
    enabled: bool,
    display: MultiProgress,
    bar: ProgressBar,
    task: &'static str,
    _logs: crate::logging::ProgressGuard,
}

impl Progress {
    pub(crate) fn new(discovery: &str, task: &'static str) -> Self {
        let enabled = crate::output::progress_enabled();
        if !enabled {
            return Self {
                enabled: false,
                display: MultiProgress::with_draw_target(ProgressDrawTarget::hidden()),
                bar: ProgressBar::hidden(),
                task,
                _logs: crate::logging::attach_progress(None),
            };
        }
        let bar = ProgressBar::hidden().with_style(
            ProgressStyle::with_template(&crate::theme::progress_template("{spinner} {msg}"))
                .expect("scanning progress template must be valid"),
        );
        bar.set_message(discovery.to_owned());
        let display = MultiProgress::with_draw_target(ProgressDrawTarget::stderr_with_hz(10));
        let bar = display.add(bar);
        let logs = crate::logging::attach_progress(Some(display.clone()));
        bar.enable_steady_tick(Duration::from_millis(100));
        bar.tick();
        Self {
            enabled: true,
            display,
            bar,
            task,
            _logs: logs,
        }
    }

    pub(crate) fn set_total(&self, total: usize) {
        if !self.enabled {
            return;
        }
        self.bar.set_length(total as u64);
        self.bar.set_style(
            ProgressStyle::with_template(&crate::theme::progress_template(&format!(
                "{{spinner}} {} {{pos}}/{{len}} [{{wide_bar}}] {{elapsed_precise}}",
                self.task
            )))
            .expect("identification progress template must be valid"),
        );
    }

    /// Changes a task label without inventing an overall percentage.
    pub(crate) fn set_message(&self, message: &str) {
        if !self.enabled {
            return;
        }
        self.bar.set_message(message.to_owned());
    }

    /// Resets elapsed time and speed when a new download attempt starts.
    pub(crate) fn start_bytes(&self, message: &str) {
        if !self.enabled {
            return;
        }
        self.bar.reset();
        self.set_message(message);
        self.bytes(0, None);
    }

    /// Shows determinate transfer progress only while its total remains usable.
    pub(crate) fn bytes(&self, received: u64, total: Option<u64>) {
        if !self.enabled {
            return;
        }
        let total = total.filter(|total| *total > 0 && received <= *total);
        let template = if let Some(total) = total {
            self.bar.set_length(total);
            "{spinner} {msg} [{wide_bar}] {percent}% {bytes}/{total_bytes} {bytes_per_sec} ETA {eta}"
        } else {
            self.bar.unset_length();
            "{spinner} {msg} {bytes} {bytes_per_sec} {elapsed_precise}"
        };
        self.bar.set_style(
            ProgressStyle::with_template(&crate::theme::progress_template(template))
                .expect("byte progress template must be valid"),
        );
        self.bar.set_position(received);
    }

    /// Returns to a phase indicator after transfer, with no stale byte percentage.
    pub(crate) fn phase(&self, message: &str) {
        if !self.enabled {
            return;
        }
        self.bar.set_style(
            ProgressStyle::with_template(&crate::theme::progress_template("{spinner} {msg}"))
                .expect("phase progress template must be valid"),
        );
        self.set_message(message);
        self.bar.force_draw();
    }

    /// Appends a plain single-line status bar beneath the main progress bar.
    pub(crate) fn add_line(&self) -> ProgressBar {
        if !self.enabled {
            return ProgressBar::hidden();
        }
        self.display.add(plain_line_bar())
    }

    /// Inserts a plain single-line status bar immediately before `before`.
    pub(crate) fn insert_line_before(&self, before: &ProgressBar) -> ProgressBar {
        if !self.enabled {
            return ProgressBar::hidden();
        }
        self.display.insert_before(before, plain_line_bar())
    }

    /// Clears and detaches a previously added sub-line bar from this progress group.
    pub(crate) fn remove_line(&self, line: &ProgressBar) {
        if !self.enabled {
            return;
        }
        line.finish_and_clear();
        self.display.remove(line);
    }

    pub(crate) fn set_position(&self, position: usize) {
        if !self.enabled {
            return;
        }
        self.bar.set_position(position as u64);
    }

    pub(crate) fn advance(&self) {
        if !self.enabled {
            return;
        }
        self.bar.inc(1);
    }

    /// Prints a line above active progress bars without disrupting redraws.
    pub(crate) fn println(&self, line: &str) {
        if !self.enabled {
            return;
        }
        let _ = self.display.println(line);
    }

    pub(crate) fn suspend<T>(&self, output: impl FnOnce() -> T) -> T {
        if !self.enabled {
            return output();
        }
        self.display.suspend(output)
    }

    /// Records `error` to logs and renders it via [`crate::diagnostics::display_error`] while
    /// suspending active progress output.
    ///
    /// # JSON Mode Contract
    /// Batch commands that embed per-item errors inside their `stdout` JSON payload MUST NOT
    /// call `progress.report(&err)` in [`crate::output::OutputFormat::Json`] mode — keep `stderr`
    /// 0 bytes and serialize the [`crate::output::shared::error::json::Error`] inside `stdout`.
    /// Only non-JSON modes or fatal pre-flight/transport errors may report diagnostics to `stderr`.
    pub(crate) fn report(&self, error: &anyhow::Error) {
        crate::logging::record_error(error);
        self.suspend(|| crate::diagnostics::display_error(error));
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        if self.enabled {
            self.bar.finish_and_clear();
            let _ = self.display.clear();
        }
    }
}

fn plain_line_bar() -> ProgressBar {
    ProgressBar::hidden().with_style(
        ProgressStyle::with_template("{msg}").expect("plain line template must be valid"),
    )
}
