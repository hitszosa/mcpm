//! Stderr preparation stages, non-blocking warnings, and download progress from Host events.

use crate::{
    display::{
        console::ConsoleWriter,
        rich::{block, line},
        style::{OutputStyle, text},
    },
    progress::Progress,
    terminal,
};
use kacco::operations::shim::{ClusterIssue, JvmOptionSource, JvmOverrideWarning};
use kacco_rich::rich;
use std::{
    io,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(crate) struct LaunchProgress {
    progress: Option<Progress>,
    message: String,
    last_draw: Option<Instant>,
    downloading: bool,
}
impl LaunchProgress {
    pub(crate) fn host_event(&mut self, message: &str, bytes: Option<(u64, Option<u64>)>) {
        let source_changed = self.message != message;
        self.phase(message);
        if let Some((received, total)) = bytes {
            if !self.downloading || source_changed || received == 0 {
                if let Some(progress) = &self.progress {
                    progress.start_bytes(&self.message);
                }
                self.downloading = true;
                self.last_draw = None;
            }
            if self
                .last_draw
                .is_none_or(|last| last.elapsed() >= Duration::from_millis(100))
                || received == 0
                || Some(received) == total
            {
                if let Some(progress) = &self.progress {
                    progress.bytes(received, total);
                }
                self.last_draw = Some(Instant::now());
            }
        } else {
            self.downloading = false;
        }
    }
    pub(crate) fn warning(&mut self, warning: &JvmOverrideWarning) {
        let style = OutputStyle::stderr();
        let earlier_flag = text(&warning.earlier_flag);
        let earlier_source = format_source(&warning.earlier_source);
        let later_flag = text(&warning.later_flag);
        let later_source = format_source(&warning.later_source);
        let message = rich!(
            "[warning:](warning) `{earlier_flag}` ({earlier_source}) appears before `{later_flag}` ({later_source}); Java may let the later option take precedence."
        );
        self.emit_warning(&message, &style);
    }
    pub(crate) fn cluster_issue(&mut self, issue: &ClusterIssue) {
        let style = OutputStyle::stderr();
        let message = crate::display::node::reload::cluster_issue_rich(issue);
        self.emit_warning(&message, &style);
    }
    fn emit_warning(&self, message: &kacco_rich::Rich, style: &OutputStyle) {
        if let Some(progress) = &self.progress {
            progress.println(&line(message, style));
        } else {
            let mut stderr = io::stderr().lock();
            let _ = block(&mut ConsoleWriter::new(&mut stderr), message, style);
        }
    }
    pub(crate) fn starting(&mut self) {
        self.phase("Starting Java");
    }
    fn phase(&mut self, message: &str) {
        if !terminal::stderr_is_tty() || console::is_dumb() || self.message == message {
            return;
        }
        self.message = text(message);
        match &self.progress {
            Some(progress) => progress.phase(&self.message),
            None => self.progress = Some(Progress::new(&self.message, "Preparing launch")),
        }
    }
}

fn format_source(source: &JvmOptionSource) -> String {
    match source {
        JvmOptionSource::LaunchExtraArguments => "launch.toml jvm.extraArguments".to_owned(),
        JvmOptionSource::ConfStructured { field } => format!("conf.toml {}", text(field)),
        JvmOptionSource::ConfExtraArguments => "conf.toml jvm.extraArguments".to_owned(),
    }
}
